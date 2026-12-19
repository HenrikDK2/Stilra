//! Process-global state of the timer sampler: slot table, wake eventfd and the
//! async-signal-safe `SIGURG` handler that records frame-pointer stacks.
use stilra_sys::{
    event::{SignalAction, SignalSet, sigaction},
    syscall::{IoVec, MAP_ANONYMOUS, MAP_FAILED, MAP_PRIVATE, PROT_READ, PROT_WRITE, mmap},
    time::monotonic_ns,
};

use std::{
    cell::UnsafeCell,
    ffi::c_void,
    io, ptr,
    sync::{
        OnceLock,
        atomic::{AtomicI32, AtomicPtr, AtomicU32, AtomicU64, Ordering::*},
    },
};

/// `SIGURG`: ignored by default and absent from the wm shutdown thread's blocked termination set
/// (`SIGPROF` and the real-time range are blocked in every thread there).
pub(super) const SAMPLE_SIGNAL: i32 = 23;
/// `si_code` of a POSIX timer expiry; anything else is a stray signal.
const SI_TIMER: i32 = -2;
pub(super) const SIGEV_THREAD_ID: u64 = 4;
const SA_SIGINFO: u32 = 4;
const SA_RESTART: u32 = 0x1000_0000;
const O_NONBLOCK_CLOEXEC: i32 = 0o4000 | 0o200_0000;
pub(super) const POLLIN: i16 = 1;
/// Threads sampled at once.
pub(super) const SLOTS: usize = 256;
/// Samples buffered per thread; a power of two.
pub(super) const RING: usize = 64;
const WATERMARK: u32 = (RING / 2) as u32;
pub(super) const DEPTH: usize = 64;
/// Bytes copied per `process_vm_readv`; frames within a copied window need no further syscall.
const WINDOW: usize = 512;
const PAGE: usize = 4096;
const USER_LIMIT: usize = 0x0000_8000_0000_0000;

pub(super) const FREE: u32 = 0;
pub(super) const CLAIMED: u32 = 1;
pub(super) const ARMED: u32 = 2;
pub(super) const RETIRING: u32 = 3;

unsafe extern "C" {
    pub(super) fn timer_create(clock: i32, event: *mut [u64; 8], timer: *mut usize) -> i32;
    pub(super) fn timer_settime(
        timer: usize,
        flags: i32,
        new: *const [i64; 4],
        old: *mut [i64; 4],
    ) -> i32;
    pub(super) fn timer_delete(timer: usize) -> i32;
    fn write(fd: i32, buffer: *const c_void, len: usize) -> isize;
    pub(super) fn read(fd: i32, buffer: *mut c_void, len: usize) -> isize;
    fn eventfd(initial: u32, flags: i32) -> i32;
    fn getpid() -> i32;
    fn process_vm_readv(
        pid: i32,
        local: *const IoVec,
        local_count: usize,
        remote: *const IoVec,
        remote_count: usize,
        flags: usize,
    ) -> isize;
    pub(super) fn poll(fds: *mut PollFd, count: usize, timeout: i32) -> i32;
    fn __errno_location() -> *mut i32;
}

#[repr(C)]
pub(super) struct PollFd {
    pub(super) fd: i32,
    pub(super) events: i16,
    pub(super) revents: i16,
}

#[repr(C)]
pub(super) struct Sample {
    pub(super) time_ns: u64,
    pub(super) len: u32,
    _pad: u32,
    pub(super) frames: [u64; DEPTH],
}

/// Single-producer (the signal handler of one thread), single-consumer (the drain thread) ring.
#[repr(C)]
pub(super) struct Slot {
    pub(super) state: AtomicU32,
    pub(super) in_handler: AtomicU32,
    pub(super) tid: AtomicU32,
    pub(super) head: AtomicU32,
    pub(super) tail: AtomicU32,
    pub(super) lost: AtomicU64,
    pub(super) samples: [UnsafeCell<Sample>; RING],
}

pub(super) static TABLE: AtomicPtr<Slot> = AtomicPtr::new(ptr::null_mut());
pub(super) static WAKE_FD: AtomicI32 = AtomicI32::new(-1);
static GLOBAL: OnceLock<Result<(), String>> = OnceLock::new();

pub(super) fn global() -> io::Result<()> {
    GLOBAL.get_or_init(init).clone().map_err(io::Error::other)
}

#[cfg(not(target_arch = "x86_64"))]
fn init() -> Result<(), String> {
    Err("timer sampler supports x86_64 only".into())
}

#[cfg(target_arch = "x86_64")]
fn init() -> Result<(), String> {
    let bytes = SLOTS * size_of::<Slot>();
    // SAFETY: anonymous zeroed private mapping; zero is a valid state for every `Slot` field.
    let table = unsafe {
        mmap(
            ptr::null_mut(),
            bytes,
            PROT_READ | PROT_WRITE,
            MAP_PRIVATE | MAP_ANONYMOUS,
            -1,
            0,
        )
    };

    if table as usize == MAP_FAILED {
        return Err(format!("mmap: {}", io::Error::last_os_error()));
    }

    // SAFETY: plain eventfd creation.
    let wake = unsafe { eventfd(0, O_NONBLOCK_CLOEXEC) };

    if wake < 0 {
        return Err(format!("eventfd: {}", io::Error::last_os_error()));
    }

    let action = SignalAction {
        handler: handler as *const () as usize,
        mask: SignalSet::default(),
        flags: SA_SIGINFO | SA_RESTART,
        restorer: 0,
    };

    // SAFETY: `action` is a valid glibc sigaction; `handler` is async-signal-safe.
    if unsafe { sigaction(SAMPLE_SIGNAL, &action, ptr::null_mut()) } < 0 {
        return Err(format!("sigaction: {}", io::Error::last_os_error()));
    }

    WAKE_FD.store(wake, Relaxed);
    TABLE.store(table.cast(), Release);

    Ok(())
}

/// Copy up to [`WINDOW`] bytes at `address` into `window` through the kernel; returns the
/// bytes copied (0 when none). `process_vm_readv` on our own pid validates every page as it
/// copies, so a page that is unmapped, even by another thread mid-walk, fails with `EFAULT`
/// instead of faulting. The remote span is split at the page boundary because a partial
/// transfer never splits one iovec. Async-signal-safe: two syscalls, no allocation; the
/// handler saves and restores `errno` around them.
fn read_window(address: usize, window: &mut [u8; WINDOW]) -> usize {
    let page_end = (address | (PAGE - 1)) + 1;
    let first = (page_end - address).min(WINDOW);
    let remote = [
        IoVec {
            ptr: address as *mut c_void,
            len: first,
        },
        IoVec {
            ptr: page_end as *mut c_void,
            len: WINDOW - first,
        },
    ];
    let local = IoVec {
        ptr: window.as_mut_ptr().cast(),
        len: WINDOW,
    };
    let spans = if first == WINDOW { 1 } else { 2 };

    // SAFETY: `local` describes the exclusive `window` buffer of WINDOW bytes; the remote
    // spans total WINDOW bytes and are only read, validated by the kernel.
    let copied = unsafe { process_vm_readv(getpid(), &local, 1, remote.as_ptr(), spans, 0) };

    // -1 (EFAULT, ESRCH) means nothing at `address` is readable: the walk ends there.
    usize::try_from(copied).unwrap_or(0)
}

/// Frame-pointer walk from the interrupted context; returns the number of frames stored.
/// Never dereferences the walked stack: every saved pair comes from a [`read_window`] copy.
fn walk(ip: u64, sp: u64, fp: u64, out: &mut [u64; DEPTH]) -> usize {
    out[0] = ip;
    let mut count = 1;
    let mut fp = fp as usize;
    let mut floor = sp as usize;
    let mut window = [0u8; WINDOW];
    let (mut low, mut high) = (0usize, 0usize);

    while count < DEPTH {
        if fp & 7 != 0 || fp < floor || fp >= USER_LIMIT {
            break;
        }

        if fp < low || fp + 16 > high {
            let copied = read_window(fp, &mut window);

            if copied < 16 {
                break;
            }

            (low, high) = (fp, fp + copied);
        }

        // `fp + 16 <= high` keeps the pair inside the copied bytes; never panic here.
        let Some(pair) = window.get(fp - low..fp - low + 16) else {
            break;
        };
        let word = |bytes: &[u8]| {
            let mut word = [0u8; 8];
            word.copy_from_slice(bytes);
            usize::from_ne_bytes(word)
        };
        let (next, ret) = (word(&pair[..8]), word(&pair[8..]));

        if ret == 0 {
            break;
        }

        out[count] = ret as u64;
        count += 1;

        if next <= fp {
            break;
        }

        floor = fp + 16;
        fp = next;
    }

    count
}

/// `SIGURG` handler. Allocation-free and lock-free; saves and restores `errno`.
unsafe extern "C" fn handler(_signal: i32, info: *mut u8, context: *mut u8) {
    // SAFETY: errno location is thread-local and async-signal-safe.
    let errno = unsafe { __errno_location() };
    // SAFETY: as above.
    let saved = unsafe { *errno };
    let table = TABLE.load(Acquire);

    // SAFETY: `si_code` is at byte 8 of siginfo; only timer expiries carry our slot index.
    let timer_signal =
        !info.is_null() && unsafe { info.add(8).cast::<i32>().read_unaligned() } == SI_TIMER;

    if !table.is_null() && timer_signal && !context.is_null() {
        // SAFETY: `info` is the kernel's siginfo; `si_value.sival_int` sits at byte 24 for timer
        // signals and carries the slot index set in `arm`.
        let index = unsafe { info.add(24).cast::<u32>().read_unaligned() } as usize;

        if index < SLOTS {
            // SAFETY: `index < SLOTS` inside the never-unmapped table; `context` is the kernel's
            // ucontext_t.
            unsafe { record(&*table.add(index), context) };
        }
    }

    // SAFETY: restoring the value read above.
    unsafe { *errno = saved };
}

/// Register offsets in x86_64 `ucontext_t.uc_mcontext.gregs`.
const GREGS: usize = 40;
const REG_RBP: usize = 10;
const REG_RSP: usize = 15;
const REG_RIP: usize = 16;

/// # Safety
/// Async-signal-safe; `context` must be the kernel-provided `ucontext_t`.
unsafe fn record(slot: &Slot, context: *mut u8) {
    if slot.state.load(Acquire) != ARMED {
        return;
    }

    slot.in_handler.fetch_add(1, AcqRel);

    if slot.state.load(Acquire) == ARMED {
        // SAFETY: `in_handler > 0` pins the slot against `release_slot` until we decrement below.
        unsafe { record_pinned(slot, context) };
    }

    slot.in_handler.fetch_sub(1, Release);
}

/// # Safety
/// Caller must hold `slot.in_handler > 0` while `slot.state == ARMED`; `context` must be valid.
unsafe fn record_pinned(slot: &Slot, context: *mut u8) {
    let head = slot.head.load(Relaxed);
    let tail = slot.tail.load(Acquire);

    if head.wrapping_sub(tail) as usize >= RING {
        slot.lost.fetch_add(1, Relaxed);
        return;
    }

    let register = |index: usize| -> u64 {
        // SAFETY: the gregs array lies inside ucontext_t.
        unsafe {
            context
                .add(GREGS + index * 8)
                .cast::<u64>()
                .read_unaligned()
        }
    };

    // SAFETY: this handler is the sole producer for the pinned slot, and the consumer reads
    // the entry only after `head` is published below.
    let entry = unsafe { &mut *slot.samples[head as usize % RING].get() };
    let len = walk(
        register(REG_RIP),
        register(REG_RSP),
        register(REG_RBP),
        &mut entry.frames,
    );

    entry.time_ns = monotonic_ns();
    entry.len = len as u32;
    slot.head.store(head.wrapping_add(1), Release);

    if head.wrapping_add(1).wrapping_sub(tail) == WATERMARK {
        let wake = WAKE_FD.load(Relaxed);
        let one = 1u64;

        // SAFETY: 8-byte write to a non-blocking eventfd that is never closed.
        unsafe { write(wake, ptr::from_ref(&one).cast(), 8) };
    }
}

#[cfg(test)]
mod tests;
