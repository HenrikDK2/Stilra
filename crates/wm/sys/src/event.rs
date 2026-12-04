//! Linux x86_64 event descriptors.
use std::{
    fs::File,
    io::{self, Read, Write},
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
    os::unix::process::CommandExt,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};

#[repr(C, packed)]
#[derive(Default, Copy, Clone)]
struct Event {
    flags: u32,
    token: u64,
}
#[repr(C)]
#[derive(Default)]
struct SignalSet([u64; 16]);
unsafe extern "C" {
    fn sigaction(sig: i32, action: *const SignalAction, old: *mut SignalAction) -> i32;
    fn raise(sig: i32) -> i32;
    fn sigwait(set: *const SignalSet, sig: *mut i32) -> i32;
    fn eventfd(value: u32, flags: i32) -> i32;
    fn _exit(status: i32) -> !;
    fn alarm(seconds: u32) -> u32;
    fn epoll_create1(flags: i32) -> i32;
    fn epoll_ctl(epfd: i32, op: i32, fd: i32, event: *mut Event) -> i32;
    fn epoll_wait(epfd: i32, events: *mut Event, n: i32, timeout: i32) -> i32;
    fn sigemptyset(set: *mut SignalSet) -> i32;
    fn sigaddset(set: *mut SignalSet, sig: i32) -> i32;
    fn pthread_sigmask(how: i32, set: *const SignalSet, old: *mut SignalSet) -> i32;
    fn signalfd(fd: i32, set: *const SignalSet, flags: i32) -> i32;
}
fn result(n: i32) -> io::Result<i32> {
    if n < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(n)
    }
}
#[path = "event_interest.rs"]
mod interest;
pub struct Poll(OwnedFd);
impl Poll {
    pub fn new() -> io::Result<Self> {
        // SAFETY: epoll_create1 returns a fresh descriptor on success.
        Ok(Self(unsafe {
            OwnedFd::from_raw_fd(result(epoll_create1(0x80000))?)
        }))
    }
    pub fn watch(&self, fd: BorrowedFd, token: u64) -> io::Result<()> {
        let mut ev = Event { flags: 1, token };
        // SAFETY: both descriptors remain live and ev is initialized C storage.
        unsafe { result(epoll_ctl(self.0.as_raw_fd(), 1, fd.as_raw_fd(), &mut ev))? };
        Ok(())
    }
    pub fn wait(&self) -> io::Result<u64> {
        Ok(self.next(-1)?.expect("infinite epoll wait cannot time out"))
    }
    fn next(&self, timeout: i32) -> io::Result<Option<u64>> {
        let mut ev = Event::default();
        loop {
            // SAFETY: one writable event is supplied for at most one result.
            let r = unsafe { epoll_wait(self.0.as_raw_fd(), &mut ev, 1, timeout) };
            if r == 1 {
                return Ok(Some(ev.token));
            }
            if r == 0 {
                return Ok(None);
            }
            let err = io::Error::last_os_error();
            if err.kind() != io::ErrorKind::Interrupted {
                return Err(err);
            }
        }
    }
}
/// Process-wide ITIMER_REAL. The shutdown thread consumes its SIGALRM.
pub struct StallWatchdog {
    last_arm: std::cell::Cell<u64>,
    seconds: u32,
}
impl StallWatchdog {
    pub fn start(seconds: u32) -> Self {
        let watchdog = Self {
            last_arm: std::cell::Cell::new(0),
            seconds,
        };
        watchdog.restart();
        watchdog
    }
    pub fn restart(&self) {
        self.arm(crate::time::monotonic_ns());
    }
    fn arm(&self, now: u64) {
        // SAFETY: alarm sets this process's one-shot timer and takes no pointers.
        unsafe {
            alarm(self.seconds);
        }
        self.last_arm.set(now);
    }
    fn disarm(&self) {
        // SAFETY: zero cancels the process timer.
        unsafe {
            alarm(0);
        }
    }
    pub fn wait(&self, poll: &Poll) -> io::Result<u64> {
        // Keep the timer across ready events. Disarm only at the idle boundary.
        if let Some(token) = poll.next(0)? {
            let now = crate::time::monotonic_ns();
            if now - self.last_arm.get() >= 1_000_000_000 {
                self.arm(now);
            }
            return Ok(token);
        }
        self.disarm();
        let token = poll.wait()?;
        self.restart();
        Ok(token)
    }
}
impl Drop for StallWatchdog {
    fn drop(&mut self) {
        self.disarm();
    }
}
// glibc x86_64 struct sigaction.
#[repr(C)]
struct SignalAction {
    handler: extern "C" fn(i32),
    mask: SignalSet,
    flags: u32,
    restorer: usize,
}
extern "C" fn fault(signal: i32) {
    crate::device::vt::emergency_restore();
    // SAFETY: SA_RESETHAND restored the default action; raise queues it for handler return.
    unsafe {
        raise(signal);
    }
}
pub(crate) fn install_fault_handlers() -> io::Result<()> {
    let action = SignalAction {
        handler: fault,
        mask: SignalSet::default(),
        flags: 0x88000000, // SA_ONSTACK | SA_RESETHAND
        restorer: 0,
    };
    for signal in [4, 5, 6, 7, 8, 11, 31] {
        // SAFETY: sigaction copies the initialized glibc action; no old action requested.
        result(unsafe { sigaction(signal, &action, std::ptr::null_mut()) })?;
    }
    Ok(())
}
static TERMINATING: AtomicBool = AtomicBool::new(false);
pub(crate) fn terminating() -> bool {
    TERMINATING.load(Ordering::Acquire)
}
pub struct Signals {
    pub termination: File,
    file: File,
    old: SignalSet,
    _thread_bound: std::marker::PhantomData<std::rc::Rc<()>>,
}
impl Signals {
    pub fn new() -> io::Result<Self> {
        let mut set = SignalSet::default();
        let mut old = SignalSet::default();
        let mut terminating = SignalSet::default();
        // SAFETY: mask storage matches glibc's sigset_t; each signal is valid.
        unsafe {
            sigemptyset(&mut set);
            for n in [10, 12, 17] {
                sigaddset(&mut set, n);
            }
        }
        // SAFETY: successful signalfd transfers ownership of a fresh fd.
        let file = unsafe { File::from_raw_fd(result(signalfd(-1, &set, 0x80800))?) };
        // SAFETY: valid Linux default-terminate signals, excluding synchronous faults
        // and the two glibc-internal real-time signals.
        unsafe {
            for n in [1, 2, 3, 13, 14, 15, 16, 24, 25, 26, 27, 29, 30]
                .into_iter()
                .chain(34..=64)
            {
                sigaddset(&mut terminating, n);
                sigaddset(&mut set, n);
            }
        }
        // SAFETY: eventfd returns an owned descriptor on success.
        let termination = unsafe { File::from_raw_fd(result(eventfd(0, 0x80000))?) };
        let mut notify = termination.try_clone()?;
        // SAFETY: both mask pointers remain valid for the call.
        let err = unsafe { pthread_sigmask(0, &set, &mut old) };
        if err != 0 {
            return Err(io::Error::from_raw_os_error(err));
        }
        let signals = Self {
            termination,
            file,
            old,
            _thread_bound: Default::default(),
        };
        std::thread::Builder::new()
            .name("wm-shutdown".into())
            .spawn(move || {
                let mut signal = 0;
                // SAFETY: this thread inherited the blocked set, and both buffers are live.
                let received = unsafe { sigwait(&terminating, &mut signal) } == 0;
                TERMINATING.store(true, Ordering::Release);
                if received && notify.write_all(&1u64.to_ne_bytes()).is_ok() {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                }
                crate::device::vt::emergency_restore();
                // Console entry may have completed an ioctl during the first restore.
                crate::device::vt::emergency_restore();
                // SAFETY: terminate all threads without destructors or locks.
                unsafe { _exit(128 + signal) }
            })?;
        Ok(signals)
    }
    pub fn read(&mut self) -> io::Result<(u32, i32)> {
        let mut record = [0; 128];
        self.file.read_exact(&mut record)?;
        Ok((
            u32::from_ne_bytes(record[..4].try_into().unwrap()),
            i32::from_ne_bytes(record[8..12].try_into().unwrap()),
        ))
    }
    pub fn restore_in_child(&self, cmd: &mut Command) {
        let mask = self.old.0;
        // SAFETY: the closure owns the mask and only calls async-signal-safe sigprocmask via pthread_sigmask.
        unsafe {
            cmd.pre_exec(move || {
                let err = pthread_sigmask(2, &SignalSet(mask), std::ptr::null_mut());
                if err == 0 {
                    Ok(())
                } else {
                    Err(io::Error::from_raw_os_error(err))
                }
            });
        }
    }
}
impl AsFd for Signals {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.file.as_fd()
    }
}
impl Drop for Signals {
    fn drop(&mut self) {
        // SAFETY: this type is thread-bound and saved the mask on this thread.
        unsafe {
            pthread_sigmask(2, &self.old, std::ptr::null_mut());
        }
    }
}

/// A one-shot CLOCK_MONOTONIC timer; zero disarms it.
pub struct Timer(File);
unsafe extern "C" {
    fn timerfd_create(clock: i32, flags: i32) -> i32;
    fn timerfd_settime(fd: i32, flags: i32, new: *const [i64; 4], old: *mut [i64; 4]) -> i32;
}
impl Timer {
    pub fn new() -> io::Result<Self> {
        // SAFETY: successful timerfd_create returns a fresh descriptor.
        Ok(Self(unsafe {
            File::from_raw_fd(result(timerfd_create(1, 0x80800))?)
        }))
    }
    pub fn set(&self, ns: u64) -> io::Result<()> {
        let spec = [
            0,
            0,
            (ns / 1_000_000_000) as i64,
            (ns % 1_000_000_000) as i64,
        ];
        // SAFETY: Linux LP64 itimerspec contains two pairs of time_t and long.
        unsafe {
            result(timerfd_settime(
                self.0.as_raw_fd(),
                0,
                &spec,
                std::ptr::null_mut(),
            ))?
        };
        Ok(())
    }
    pub fn consume(&mut self) -> io::Result<()> {
        self.0.read_exact(&mut [0; 8])
    }
}
impl AsFd for Timer {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}
