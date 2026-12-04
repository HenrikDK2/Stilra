//! Linux x86_64 event descriptors.
use std::{
    fs::File,
    io::{self, Read},
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
    os::unix::process::CommandExt,
    process::Command,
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
        let mut ev = Event::default();
        loop {
            // SAFETY: one writable event is supplied for at most one result.
            let r = unsafe { epoll_wait(self.0.as_raw_fd(), &mut ev, 1, -1) };
            if r == 1 {
                return Ok(ev.token);
            }
            let err = io::Error::last_os_error();
            if err.kind() != io::ErrorKind::Interrupted {
                return Err(err);
            }
        }
    }
}
pub struct Signals {
    file: File,
    old: SignalSet,
    _thread_bound: std::marker::PhantomData<std::rc::Rc<()>>,
}
impl Signals {
    pub fn new() -> io::Result<Self> {
        let mut set = SignalSet::default();
        let mut old = SignalSet::default();
        // SAFETY: mask storage matches glibc's sigset_t; each signal is valid.
        unsafe {
            sigemptyset(&mut set);
            for n in [1, 2, 3, 10, 12, 15, 17] {
                sigaddset(&mut set, n);
            }
        }
        // SAFETY: successful signalfd transfers ownership of a fresh fd.
        let file = unsafe { File::from_raw_fd(result(signalfd(-1, &set, 0x80800))?) };
        // SAFETY: both mask pointers remain valid for the call.
        let err = unsafe { pthread_sigmask(0, &set, &mut old) };
        if err != 0 {
            return Err(io::Error::from_raw_os_error(err));
        }
        Ok(Self {
            file,
            old,
            _thread_bound: Default::default(),
        })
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
