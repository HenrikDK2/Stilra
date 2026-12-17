//! Bounded background loads for the contention journeys: a compile-like CPU load, a large file
//! copy and memory pressure. Every load has a size cap derived from the host and a hard deadline,
//! so a run can never exhaust the machine; dropping the guard stops and cleans up.

use crate::common::Result;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;
/// No load runs longer than this, whatever the phase asks.
pub(super) const MAX_SECONDS: u64 = 30;
/// Memory load: at most this much, and never more than half of what the host has available.
const MEM_CAP: u64 = 6 * GIB;
/// Below this much available memory the pressure phase is skipped rather than risking an OOM.
const MEM_FLOOR: u64 = 512 * MIB;
/// File copy: between these sizes, and never more than an eighth of the free disk.
const IO_MIN: u64 = 64 * MIB;
const IO_CAP: u64 = GIB;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Cpu,
    Io,
    Mem,
}

/// What the host offers; a plain value so the bounds are testable.
#[derive(Clone, Copy, Debug)]
pub(super) struct Host {
    pub cores: usize,
    pub mem_available: u64,
    pub disk_free: u64,
}

/// The limits one load runs under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Bounds {
    pub threads: usize,
    pub bytes: u64,
    pub seconds: u64,
}

/// Limits for `kind` on `host` held for at most `seconds`; `None` when the host is too small.
pub(super) fn bounds(kind: Kind, host: Host, seconds: u64) -> Option<Bounds> {
    let seconds = seconds.clamp(1, MAX_SECONDS);
    match kind {
        Kind::Cpu => Some(Bounds {
            threads: host.cores.max(1),
            bytes: 0,
            seconds,
        }),
        Kind::Io => {
            let bytes = (host.disk_free / 8).min(IO_CAP);
            (bytes >= IO_MIN).then_some(Bounds {
                threads: 1,
                bytes,
                seconds,
            })
        }
        Kind::Mem => {
            let bytes = (host.mem_available / 2).min(MEM_CAP);
            (host.mem_available >= MEM_FLOOR * 2).then_some(Bounds {
                threads: 1,
                bytes,
                seconds,
            })
        }
    }
}

impl Host {
    pub(super) fn probe(dir: &Path) -> Self {
        let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let mem_kib = meminfo
            .lines()
            .find_map(|line| line.strip_prefix("MemAvailable:"))
            .and_then(|rest| rest.split_whitespace().next()?.parse::<u64>().ok())
            .unwrap_or(0);
        Self {
            cores: std::thread::available_parallelism().map_or(1, usize::from),
            mem_available: mem_kib * 1024,
            disk_free: disk_free(dir),
        }
    }
}

fn disk_free(dir: &Path) -> u64 {
    Command::new("df")
        .args(["-Pk"])
        .arg(dir)
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .and_then(|text| {
            let line = text.lines().nth(1)?.to_owned();
            line.split_whitespace().nth(3)?.parse::<u64>().ok()
        })
        .map_or(0, |kib| kib * 1024)
}

/// A running load; stops, joins and removes its files when dropped.
pub(super) struct Load {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
    files: Vec<PathBuf>,
}

impl Load {
    /// Start `kind` under `bounds`; scratch files go in `dir`.
    pub(super) fn start(kind: Kind, bounds: Bounds, dir: &Path) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let deadline = Instant::now() + Duration::from_secs(bounds.seconds);
        let mut load = Self {
            stop: stop.clone(),
            threads: Vec::new(),
            files: Vec::new(),
        };
        let live = move || !stop.load(Ordering::Relaxed) && Instant::now() < deadline;
        match kind {
            Kind::Cpu => {
                for seed in 0..bounds.threads {
                    let live = live.clone();
                    load.threads
                        .push(std::thread::spawn(move || compile_like(seed as u64, live)));
                }
            }
            Kind::Io => {
                let source = dir.join("load-source");
                let copy = dir.join("load-copy");
                load.files = vec![source.clone(), copy.clone()];
                let bytes = bounds.bytes;
                load.threads.push(std::thread::spawn(move || {
                    copy_loop(&source, &copy, bytes, live);
                }));
            }
            Kind::Mem => {
                let bytes = bounds.bytes as usize;
                load.threads
                    .push(std::thread::spawn(move || hold_memory(bytes, live)));
            }
        }
        Ok(load)
    }
}

impl Drop for Load {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
        for file in &self.files {
            let _ = fs::remove_file(file);
        }
    }
}

/// Allocation, hashing and sorting in a loop: the mix a compiler gives the scheduler.
fn compile_like(seed: u64, live: impl Fn() -> bool) {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    while live() {
        let mut items: Vec<u64> = (0..32_768)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state
            })
            .collect();
        items.sort_unstable();
        state ^= items[items.len() / 2];
    }
    std::hint::black_box(state);
}

/// Write a file of `bytes`, then copy it over and over until the load stops.
fn copy_loop(source: &Path, copy: &Path, bytes: u64, live: impl Fn() -> bool) {
    let chunk = vec![0xA5_u8; MIB as usize];
    let Ok(mut file) = fs::File::create(source) else {
        return;
    };
    let mut written = 0;
    while written < bytes && live() {
        if std::io::Write::write_all(&mut file, &chunk).is_err() {
            return;
        }
        written += MIB;
    }
    let _ = file.sync_all();
    while live() {
        if fs::copy(source, copy).is_err() {
            return;
        }
    }
}

/// Touch `bytes` of memory page by page, hold them until the load stops, then free them.
fn hold_memory(bytes: usize, live: impl Fn() -> bool) {
    let mut held: Vec<Vec<u8>> = Vec::new();
    let mut total = 0;
    while total < bytes && live() {
        let size = (bytes - total).min(MIB as usize * 16);
        held.push(vec![1_u8; size]);
        total += size;
    }
    while live() {
        for block in &mut held {
            for page in block.chunks_mut(4096).step_by(16) {
                page[0] = page[0].wrapping_add(1);
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests;
