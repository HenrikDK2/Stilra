//! Signal routing: event-loop signals arrive on a signalfd, terminating
//! signals wake a shutdown thread, and synchronous faults restore the console.
use std::{
    fs::File,
    io::{self, Read, Write},
    ops::Range,
    os::fd::{AsFd, BorrowedFd, FromRawFd},
    os::unix::process::CommandExt,
    process::Command,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use super::O_CLOEXEC;
use crate::{syscall::O_NONBLOCK, syscall::check};

mod child;
pub use child::restore_signals_in_child;
mod watch;
pub use watch::{SignalEvent, SignalWatch};
mod worker;
pub use worker::spawn_signal_blocked;

// asm-generic/signal.h signal numbers.
const SIGHUP: i32 = 1;
const SIGINT: i32 = 2;
const SIGQUIT: i32 = 3;
const SIGILL: i32 = 4;
const SIGTRAP: i32 = 5;
const SIGABRT: i32 = 6;
const SIGBUS: i32 = 7;
const SIGFPE: i32 = 8;
const SIGUSR1: i32 = 10;
const SIGSEGV: i32 = 11;
const SIGUSR2: i32 = 12;
const SIGPIPE: i32 = 13;
const SIGALRM: i32 = 14;
const SIGTERM: i32 = 15;
const SIGSTKFLT: i32 = 16;
const SIGCHLD: i32 = 17;
const SIGXFSZ: i32 = 25;
const SIGVTALRM: i32 = 26;
const SIGPROF: i32 = 27;
const SIGIO: i32 = 29;
const SIGPWR: i32 = 30;
const SIGSYS: i32 = 31;

/// glibc `SIGRTMIN`. Kernel signals 32 and 33 are reserved for glibc itself.
const SIGRTMIN: i32 = 34;
/// Kernel `_NSIG`, the last real-time signal.
const SIGRTMAX: i32 = 64;

/// Synchronous faults whose handler restores the console before dying.
const FAULT_SIGNALS: [i32; 7] = [SIGILL, SIGTRAP, SIGABRT, SIGBUS, SIGFPE, SIGSEGV, SIGSYS];

/// Signals the event loop reads from the signalfd: VT release, VT acquire
/// (or headless dump and exit requests) and child exit.
const EVENT_LOOP_SIGNALS: [i32; 3] = [SIGUSR1, SIGUSR2, SIGCHLD];

/// Signals whose default action terminates the process, apart from the
/// synchronous faults and the event-loop signals. SIGXCPU is left to
/// `scheduling::guard_realtime_thread`, which demotes the realtime thread. The real-time range
/// `SIGRTMIN..=SIGRTMAX` joins them.
const TERMINATION_SIGNALS: [i32; 12] = [
    SIGHUP, SIGINT, SIGQUIT, SIGPIPE, SIGALRM, SIGTERM, SIGSTKFLT, SIGXFSZ, SIGVTALRM, SIGPROF,
    SIGIO, SIGPWR,
];

// asm-generic/signal-defs.h sigaction flags and pthread_sigmask operations.
const SA_ONSTACK: u32 = 0x0800_0000;
const SA_RESETHAND: u32 = 0x8000_0000;
const SIG_BLOCK: i32 = 0;
const SIG_SETMASK: i32 = 2;

// linux/signalfd.h and linux/eventfd.h creation flags.
const SFD_NONBLOCK: i32 = O_NONBLOCK;
const SFD_CLOEXEC: i32 = O_CLOEXEC;
const EFD_CLOEXEC: i32 = O_CLOEXEC;

/// signalfd creates a new descriptor when passed -1.
const NEW_SIGNALFD: i32 = -1;

// linux/signalfd.h `struct signalfd_siginfo`: size and field byte ranges.
const SIGINFO_SIZE: usize = 128;
const SIGINFO_SIGNO: Range<usize> = 0..4;
const SIGINFO_CODE: Range<usize> = 8..12;

/// Shells report death by signal as this offset plus the signal number.
const EXIT_STATUS_SIGNAL_BASE: i32 = 128;

/// glibc `sigset_t`: 1024 signal bits.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SignalSet([u64; 16]);

/// glibc x86_64 `struct sigaction`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SignalAction {
    pub handler: usize,
    pub mask: SignalSet,
    pub flags: u32,
    pub restorer: usize,
}

unsafe extern "C" {
    pub fn sigaction(signal: i32, action: *const SignalAction, old: *mut SignalAction) -> i32;
    fn raise(signal: i32) -> i32;
    fn sigwait(set: *const SignalSet, signal: *mut i32) -> i32;
    fn eventfd(initial_value: u32, flags: i32) -> i32;
    fn _exit(status: i32) -> !;
    fn sigemptyset(set: *mut SignalSet) -> i32;
    fn sigaddset(set: *mut SignalSet, signal: i32) -> i32;
    fn pthread_sigmask(how: i32, set: *const SignalSet, old: *mut SignalSet) -> i32;
    fn signalfd(fd: i32, set: *const SignalSet, flags: i32) -> i32;
}

impl SignalSet {
    fn clear(&mut self) {
        // SAFETY: `self` is writable storage of glibc's sigset_t size.
        unsafe {
            sigemptyset(self);
        }
    }

    fn add(&mut self, signal: i32) {
        // SAFETY: `self` is writable storage of glibc's sigset_t size and
        // callers pass valid Linux signal numbers.
        unsafe {
            sigaddset(self, signal);
        }
    }
}

/// `pthread_sigmask` for the calling thread, optionally saving the old mask.
///
/// Only calls `pthread_sigmask`, so it is async-signal-safe after fork.
fn change_mask(how: i32, set: &SignalSet, previous: Option<&mut SignalSet>) -> io::Result<()> {
    let previous = previous.map_or(std::ptr::null_mut(), std::ptr::from_mut);

    // SAFETY: `set` is a readable sigset_t and `previous` is null or a
    // writable sigset_t, both live for the call.
    let error = unsafe { pthread_sigmask(how, set, previous) };

    if error == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(error))
    }
}

extern "C" fn fault(signal: i32) {
    emergency_restore();

    // SAFETY: SA_RESETHAND restored the default action before this handler
    // ran, so the raised signal is delivered with that action once the
    // handler returns.
    unsafe {
        raise(signal);
    }
}

/// Console restore hook, run on synchronous faults and before shutdown exits.
/// Registered by the console owner (`stilra-sys-display`); must be async-signal-safe.
static EMERGENCY_RESTORE: OnceLock<fn()> = OnceLock::new();

fn emergency_restore() {
    if let Some(restore) = EMERGENCY_RESTORE.get() {
        restore();
    }
}

/// Register `restore` (async-signal-safe) as the console restore hook, then restore the
/// console on synchronous faults and die with the default action. The first hook stays.
/// SIGBUS goes through [`crate::fault_guard`], so guarded shared-mapping writes still
/// survive a peer's truncation.
pub fn install_fault_handlers(restore: fn()) -> io::Result<()> {
    let _ = EMERGENCY_RESTORE.set(restore);
    let action = SignalAction {
        handler: fault as extern "C" fn(i32) as usize,
        mask: SignalSet::default(),
        flags: SA_ONSTACK | SA_RESETHAND,
        restorer: 0,
    };

    for signal in FAULT_SIGNALS {
        if signal == SIGBUS {
            // `FaultGuard` owns SIGBUS: replacing its handler would turn a peer's
            // truncation of a guarded shared mapping into a crash. It forwards the
            // faults no guard covers to this action.
            crate::fault_guard::chain_fallback(action)?;
            continue;
        }

        // SAFETY: `action` is an initialized glibc sigaction that sigaction
        // copies; no old action is requested.
        check(unsafe { sigaction(signal, &action, std::ptr::null_mut()) })?;
    }

    Ok(())
}

/// Set once the shutdown thread has received a terminating signal.
static TERMINATING: AtomicBool = AtomicBool::new(false);

pub fn terminating() -> bool {
    TERMINATING.load(Ordering::Acquire)
}

/// Owns the blocked signal mask of the event-loop thread.
///
/// Event-loop signals are read from the signalfd behind `AsFd`. On a
/// terminating signal a shutdown thread writes `termination`, waits the
/// shutdown deadline, restores the console and exits the process.
pub struct Signals {
    /// eventfd that becomes readable when shutdown starts.
    pub termination: File,
    /// Nonblocking signalfd for `EVENT_LOOP_SIGNALS`.
    signal_file: File,
    /// Mask in effect before construction, restored on drop and in children.
    previous_mask: SignalSet,
    /// The mask belongs to the constructing thread, so `Signals` stays on it.
    _thread_bound: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl Signals {
    pub fn new() -> io::Result<Self> {
        Self::with_shutdown_deadline(Duration::from_secs(2))
    }

    /// Block all handled signals on this thread and start the shutdown
    /// thread, which gives the event loop `deadline` to exit on its own.
    pub fn with_shutdown_deadline(deadline: Duration) -> io::Result<Self> {
        let mut blocked = SignalSet::default();
        let mut previous_mask = SignalSet::default();
        let mut termination_set = SignalSet::default();

        blocked.clear();

        for signal in EVENT_LOOP_SIGNALS {
            blocked.add(signal);
        }

        let signal_file = signal_file(&blocked)?;

        for signal in TERMINATION_SIGNALS.into_iter().chain(SIGRTMIN..=SIGRTMAX) {
            termination_set.add(signal);
            blocked.add(signal);
        }

        // SAFETY: eventfd takes no pointers.
        let termination_fd = check(unsafe { eventfd(0, EFD_CLOEXEC) })?;
        // SAFETY: a successful eventfd returns a fresh descriptor nothing else owns.
        let termination = unsafe { File::from_raw_fd(termination_fd) };
        let notify = termination.try_clone()?;

        // The shutdown thread inherits this mask, which sigwait requires.
        change_mask(SIG_BLOCK, &blocked, Some(&mut previous_mask))?;
        child::remember(previous_mask);

        let signals = Self {
            termination,
            signal_file,
            previous_mask,
            _thread_bound: Default::default(),
        };

        std::thread::Builder::new()
            .name("wm-shutdown".into())
            .spawn(move || shutdown_thread(&termination_set, notify, deadline))?;

        Ok(signals)
    }

    /// Read one pending signal as `(ssi_signo, ssi_code)`.
    pub fn read(&mut self) -> io::Result<(u32, i32)> {
        read_signal(&mut self.signal_file)
    }

    /// Give `command`'s child the signal mask from before construction, and undo what this
    /// process changed for itself: its descriptor limit and its environment (`own_env`).
    pub fn restore_in_child(&self, command: &mut Command) {
        restore_child_mask(command, self.previous_mask);
        crate::oom::raise_in_child(command);
        crate::file_limit::restore_in_child(command);
        crate::own_env::restore_in_child(command);
    }
}

fn signal_file(set: &SignalSet) -> io::Result<File> {
    // SAFETY: `set` is a readable sigset_t for the call.
    let fd = check(unsafe { signalfd(NEW_SIGNALFD, set, SFD_NONBLOCK | SFD_CLOEXEC) })?;
    // SAFETY: a successful signalfd returns a fresh descriptor nothing else owns.
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn read_signal(file: &mut File) -> io::Result<(u32, i32)> {
    let mut record = [0; SIGINFO_SIZE];
    file.read_exact(&mut record)?;
    let signal = u32::from_ne_bytes(record[SIGINFO_SIGNO].try_into().expect("four bytes"));
    let code = i32::from_ne_bytes(record[SIGINFO_CODE].try_into().expect("four bytes"));

    Ok((signal, code))
}

fn restore_child_mask(command: &mut Command, mask: SignalSet) {
    // SAFETY: the closure owns a copy of the mask and only calls
    // change_mask, which is async-signal-safe, between fork and exec.
    unsafe {
        command.pre_exec(move || change_mask(SIG_SETMASK, &mask, None));
    }
}

pub fn unblock_termination_in_child(command: &mut Command) {
    const SIG_UNBLOCK: i32 = 1;
    let mut mask = SignalSet::default();
    mask.clear();
    mask.add(SIGTERM);

    // SAFETY: the closure owns the signal set and calls only async-signal-safe sigprocmask.
    unsafe {
        command.pre_exec(move || change_mask(SIG_UNBLOCK, &mask, None));
    }
}

/// Body of the shutdown thread. Never returns: it ends the whole process.
fn shutdown_thread(termination_set: &SignalSet, mut notify: File, deadline: Duration) -> ! {
    let mut signal = 0;

    // SAFETY: this thread inherited the blocked termination set, and both
    // pointers are live for the call.
    let received = unsafe { sigwait(termination_set, &mut signal) } == 0;
    TERMINATING.store(true, Ordering::Release);

    if received && notify.write_all(&1u64.to_ne_bytes()).is_ok() {
        std::thread::sleep(deadline);
    }

    emergency_restore();
    // Console entry may have completed an ioctl during the first restore.
    emergency_restore();

    // SAFETY: _exit ends all threads without running destructors or taking locks.
    unsafe { _exit(EXIT_STATUS_SIGNAL_BASE + signal) }
}

impl AsFd for Signals {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.signal_file.as_fd()
    }
}

impl Drop for Signals {
    fn drop(&mut self) {
        // Restore on the thread that saved the mask; `Signals` is thread-bound.
        let _ = change_mask(SIG_SETMASK, &self.previous_mask, None);
    }
}
