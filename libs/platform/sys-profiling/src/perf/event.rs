//! `perf_event_open(2)` backend: one task-clock event and mmap ring per thread.

use super::CpuSample;
use std::{
    ffi::{c_long, c_void},
    fs, io,
    os::fd::RawFd,
    ptr,
    sync::atomic::{AtomicU64, Ordering::*},
};

use stilra_sys::syscall::{MAP_FAILED, MAP_SHARED, PROT_READ, PROT_WRITE, mmap, munmap};

const SYS_PERF_EVENT_OPEN: c_long = 298;
const PERF_TYPE_SOFTWARE: u32 = 1;
const PERF_COUNT_SW_TASK_CLOCK: u64 = 1;
const SAMPLE_IP: u64 = 1;
const SAMPLE_TID: u64 = 2;
const SAMPLE_TIME: u64 = 4;
const SAMPLE_CALLCHAIN: u64 = 32;
const FLAG_EXCLUDE_KERNEL: u64 = 1 << 5;
const FLAG_EXCLUDE_HV: u64 = 1 << 6;
const FLAG_FREQ: u64 = 1 << 10;
const FLAG_WATERMARK: u64 = 1 << 14;
const FLAG_EXCLUDE_CALLCHAIN_KERNEL: u64 = 1 << 21;
const FLAG_USE_CLOCKID: u64 = 1 << 25;
const CLOCK_MONOTONIC: i32 = 1;
const PERF_FLAG_FD_CLOEXEC: u64 = 8;
const RECORD_LOST: u32 = 2;
const RECORD_SAMPLE: u32 = 9;
/// `perf_event_header.misc` CPU-mode bits and their kernel value.
const MISC_CPUMODE_MASK: u16 = 7;
const MISC_KERNEL: u16 = 1;
/// Callchain entries at or above this are `PERF_CONTEXT_*` markers, not addresses.
const CONTEXT_FLOOR: u64 = 0xffff_ffff_ffff_f000;
const MAX_STACK: u16 = 64;
const PAGE: usize = 4096;
const POLLIN: i16 = 1;
/// Offsets inside `struct perf_event_mmap_page`.
const HEAD: usize = 1024;
const TAIL: usize = 1032;
const DATA_OFFSET: usize = 1040;
const DATA_SIZE: usize = 1048;

unsafe extern "C" {
    fn syscall(number: c_long, ...) -> c_long;
    fn close(fd: i32) -> i32;
    fn poll(fds: *mut PollFd, count: usize, timeout: i32) -> i32;
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

struct Ring {
    tid: u32,
    fd: RawFd,
    base: *mut c_void,
    map_len: usize,
}

impl Ring {
    fn word(&self, offset: usize) -> &AtomicU64 {
        // SAFETY: the metadata page is mapped for the life of `self`; offsets are 8-aligned.
        unsafe { &*self.base.cast::<u8>().add(offset).cast::<AtomicU64>() }
    }

    /// The data area as the kernel describes it, or `None` when that lies outside our
    /// mapping (the metadata words are never trusted to index memory).
    fn data_area(&self) -> Option<RingArea> {
        let offset = self.word(DATA_OFFSET).load(Relaxed) as usize;
        let size = self.word(DATA_SIZE).load(Relaxed) as usize;
        let len = if size == 0 { self.map_len - PAGE } else { size };
        let start = if offset == 0 { PAGE } else { offset };

        if start < PAGE || len < 8 || start.checked_add(len).is_none_or(|end| end > self.map_len) {
            return None;
        }

        Some(RingArea {
            // SAFETY: `start + len <= map_len`, checked above, keeps the pointer in the mapping.
            base: unsafe { self.base.cast::<u8>().add(start) },
            len,
        })
    }

    fn drain(&self, out: &mut Vec<CpuSample>, lost: &mut u64) {
        let head = self.word(HEAD).load(Acquire);
        let mut tail = self.word(TAIL).load(Relaxed);
        let Some(ring) = self.data_area() else {
            return;
        };

        // The ring holds at most `ring.len` unread bytes; a larger gap means corrupt
        // metadata or `head < tail` and would otherwise loop up to `u64::MAX / 8` times.
        if head.wrapping_sub(tail) > ring.len as u64 {
            return;
        }
        let mut header = [0u8; 8];
        let mut body = Vec::new();

        while head.wrapping_sub(tail) >= 8 {
            let at = (tail % ring.len as u64) as usize;
            ring.copy(at, &mut header);
            let kind = u32::from_ne_bytes([header[0], header[1], header[2], header[3]]);
            let length = usize::from(u16::from_ne_bytes([header[6], header[7]]));

            // A record longer than the ring or the published bytes is corrupt or unfinished.
            if length < 8 || length > ring.len || head.wrapping_sub(tail) < length as u64 {
                break;
            }

            body.resize(length, 0);
            ring.copy(at, &mut body);

            match kind {
                RECORD_SAMPLE => {
                    let misc = u16::from_ne_bytes([body[4], body[5]]);
                    out.extend(sample(&body[8..], misc & MISC_CPUMODE_MASK == MISC_KERNEL));
                }
                RECORD_LOST => {
                    *lost += body.get(16..24).map_or(0, |id| {
                        u64::from_ne_bytes(id.try_into().expect("eight bytes"))
                    });
                }
                _ => {}
            }

            tail = tail.wrapping_add(length as u64);
        }

        self.word(TAIL).store(tail, Release);
    }
}

/// The ring's data area. The kernel keeps writing the bytes past `head`, so no Rust
/// reference ever covers the area: [`RingArea::copy`] copies only published records.
struct RingArea {
    base: *const u8,
    len: usize,
}

impl RingArea {
    /// Copy `out.len()` (at most `len`) bytes starting at `at < len`, wrapping at the end.
    fn copy(&self, at: usize, out: &mut [u8]) {
        assert!(
            at < self.len && out.len() <= self.len,
            "ring copy out of bounds"
        );
        let first = out.len().min(self.len - at);

        // SAFETY: both source spans lie inside the data area (asserted above) and the
        // kernel published them (`tail..head`), so it does not write them concurrently;
        // `out` is a distinct Rust buffer.
        unsafe {
            ptr::copy_nonoverlapping(self.base.add(at), out.as_mut_ptr(), first);
            ptr::copy_nonoverlapping(self.base, out.as_mut_ptr().add(first), out.len() - first);
        }
    }
}

impl Drop for Ring {
    fn drop(&mut self) {
        // SAFETY: unmapping and closing what `open_ring` created; nothing uses them afterwards.
        unsafe {
            munmap(self.base, self.map_len);
            close(self.fd);
        }
    }
}

/// Per-thread perf events for this process and their rings.
pub(super) struct PerfSampler {
    attr: [u64; 16],
    data: usize,
    rings: Vec<Ring>,
    lost: u64,
    /// Whether kernel-mode samples are recorded (else user-only after a refused open).
    kernel: bool,
    /// Threads that could not be sampled (ring limit, exited), for the status line.
    uncovered: u32,
}

// SAFETY: the mappings are only touched through `&mut self`; the raw pointers own no thread state.
unsafe impl Send for PerfSampler {}

fn attr(hz: u64, watermark: u32, kernel: bool) -> [u64; 16] {
    let mut raw = [0u64; 16];
    raw[0] = u64::from(PERF_TYPE_SOFTWARE) | (128u64 << 32);
    raw[1] = PERF_COUNT_SW_TASK_CLOCK;
    raw[2] = hz;
    raw[3] = SAMPLE_IP | SAMPLE_TID | SAMPLE_TIME | SAMPLE_CALLCHAIN;
    raw[5] = if kernel { 0 } else { FLAG_EXCLUDE_KERNEL }
        | FLAG_EXCLUDE_HV
        | FLAG_FREQ
        | FLAG_WATERMARK
        | FLAG_EXCLUDE_CALLCHAIN_KERNEL
        | FLAG_USE_CLOCKID;
    raw[6] = u64::from(watermark);
    // clockid i32 at byte 92 (high half of word 11).
    raw[11] = u64::from(CLOCK_MONOTONIC as u32) << 32;
    // sample_max_stack u16 at byte 108 (low half of word 13 is aux_watermark).
    raw[13] = u64::from(MAX_STACK) << 32;

    raw
}

fn open_ring(attr: &[u64; 16], tid: u32, data: usize) -> io::Result<Ring> {
    // SAFETY: `attr` is a valid, zero-padded 128-byte perf_event_attr that outlives the call.
    let fd = unsafe {
        syscall(
            SYS_PERF_EVENT_OPEN,
            attr.as_ptr(),
            tid as c_long,
            -1 as c_long,
            -1 as c_long,
            PERF_FLAG_FD_CLOEXEC as c_long,
        )
    };

    if fd < 0 {
        return Err(io::Error::last_os_error());
    }

    let fd = fd as RawFd;
    let map_len = PAGE + data;
    // SAFETY: maps the event's ring read/write (the tail is ours to advance); the kernel
    // validates the size and the result is checked below.
    let base = unsafe {
        mmap(
            ptr::null_mut(),
            map_len,
            PROT_READ | PROT_WRITE,
            MAP_SHARED,
            fd,
            0,
        )
    };

    if base as usize == MAP_FAILED {
        let error = io::Error::last_os_error();

        // SAFETY: closing the descriptor opened above.
        unsafe { close(fd) };
        return Err(io::Error::new(error.kind(), format!("mmap: {error}")));
    }

    Ok(Ring {
        tid,
        fd,
        base,
        map_len,
    })
}

impl PerfSampler {
    pub(super) fn open(hz: u64, pages_log2: u32) -> io::Result<Self> {
        let data = PAGE << pages_log2;
        let watermark = (data / 2) as u32;
        // The main thread (tid == pid) lives as long as the process: probe with it so the
        // error names the real cause, then cover the rest. Kernel samples need
        // `perf_event_paranoid <= 1` or CAP_PERFMON; without them (EACCES/EPERM) go user-only.
        let (raw, kernel, lead) =
            match open_ring(&attr(hz, watermark, true), std::process::id(), data) {
                Ok(lead) => (attr(hz, watermark, true), true, lead),
                Err(error) if matches!(error.raw_os_error(), Some(1 | 13)) => {
                    let raw = attr(hz, watermark, false);
                    let lead = open_ring(&raw, std::process::id(), data)?;
                    (raw, false, lead)
                }
                Err(error) => return Err(error),
            };
        let mut sampler = Self {
            attr: raw,
            data,
            rings: vec![lead],
            kernel,
            lost: 0,
            uncovered: 0,
        };

        sampler.refresh();

        Ok(sampler)
    }

    /// Cover threads started since the last call and forget threads that exited.
    pub fn refresh(&mut self) {
        let Ok(entries) = fs::read_dir("/proc/self/task") else {
            return;
        };

        let live: Vec<u32> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .collect();
        // perf-ok: small bounded `live`; linear scan beats building an index
        self.rings.retain(|ring| live.contains(&ring.tid));
        self.uncovered = 0;

        for tid in live {
            // perf-ok: small bounded `rings`; linear scan beats building an index
            if self.rings.iter().any(|ring| ring.tid == tid) {
                continue;
            }

            match open_ring(&self.attr, tid, self.data) {
                Ok(ring) => self.rings.push(ring),
                Err(_) => self.uncovered += 1,
            }
        }
    }

    /// Whether samples taken in kernel mode are recorded.
    pub fn kernel_included(&self) -> bool {
        self.kernel
    }

    /// Threads without a ring (limit reached or just exited).
    pub fn uncovered(&self) -> u32 {
        self.uncovered
    }

    /// Block until a ring passes its watermark, `extra` becomes readable (stop request) or
    /// `timeout_ms` passes (-1 forever). Returns whether a ring has data.
    pub fn wait(&self, extra: RawFd, timeout_ms: i32) -> bool {
        let mut fds: Vec<PollFd> = self
            .rings
            .iter()
            .map(|ring| PollFd {
                fd: ring.fd,
                events: POLLIN,
                revents: 0,
            })
            .chain([PollFd {
                fd: extra,
                events: POLLIN,
                revents: 0,
            }])
            .collect();
        // SAFETY: `fds` is a valid array of `fds.len()` pollfd structs.
        let ready = unsafe { poll(fds.as_mut_ptr(), fds.len(), timeout_ms) };

        ready > 0 && fds[..fds.len() - 1].iter().any(|fd| fd.revents != 0)
    }

    /// Samples dropped because a ring was full when the kernel wrote them.
    pub fn lost(&self) -> u64 {
        self.lost
    }

    /// Move every complete record out of every ring.
    pub fn drain(&mut self, out: &mut Vec<CpuSample>) {
        for ring in &self.rings {
            ring.drain(out, &mut self.lost);
        }
    }
}

/// Body layout for IP|TID|TIME|CALLCHAIN: ip, pid:tid, time, nr, nr × ip.
fn sample(body: &[u8], kernel: bool) -> Option<CpuSample> {
    let word = |index: usize| -> Option<u64> {
        Some(u64::from_ne_bytes(
            body.get(index * 8..index * 8 + 8)?.try_into().ok()?,
        ))
    };

    let ids = word(1)?;
    let count = word(3)? as usize;
    let frames = (0..count.min(usize::from(MAX_STACK)))
        .filter_map(|index| word(4 + index))
        .filter(|address| *address < CONTEXT_FLOOR)
        .collect();

    Some(CpuSample {
        time_ns: word(2)?,
        tid: (ids >> 32) as u32,
        frames,
        kernel,
    })
}

#[cfg(test)]
mod tests;
