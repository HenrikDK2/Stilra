// Linux x86_64 UAPI. epoll_event is packed on this target.
#[cfg(not(all(target_os="linux", target_arch="x86_64")))]
compile_error!("this measurement implements the x86_64 Linux epoll ABI only");

use std::{io, os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd}};

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct Event { flags: u32, tag: u64 }

unsafe extern "C" {
    fn epoll_create1(flags: i32) -> i32;
    fn epoll_ctl(epfd: i32, op: i32, fd: i32, ev: *mut Event) -> i32;
    fn epoll_wait(epfd: i32, events: *mut Event, maxevents: i32, timeout: i32) -> i32;
}

pub struct WaitSet(OwnedFd);
impl WaitSet {
    pub fn new(fds: &[BorrowedFd<'_>]) -> io::Result<Self> {
        // EPOLL_CLOEXEC. Successful create returns a freshly owned fd.
        let fd = unsafe { epoll_create1(0x80000) };
        if fd < 0 { return Err(io::Error::last_os_error()); }
        let set = Self(unsafe { OwnedFd::from_raw_fd(fd) });
        for (i, source) in fds.iter().enumerate() {
            let mut ev = Event { flags: 1, tag: i as u64 };
            // EPOLL_CTL_ADD duplicates the event fields into the kernel.
            if unsafe { epoll_ctl(fd, 1, source.as_raw_fd(), &mut ev) } < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(set)
    }
    pub fn wait(&self) -> io::Result<()> {
        let mut events = [Event { flags: 0, tag: 0 }; 2];
        loop {
            // The buffer has capacity for two kernel ABI records. -1 blocks indefinitely.
            if unsafe { epoll_wait(self.0.as_fd().as_raw_fd(), events.as_mut_ptr(), 2, -1) } >= 0 {
                return Ok(());
            }
            let err = io::Error::last_os_error();
            if err.kind() != io::ErrorKind::Interrupted { return Err(err); }
        }
    }
}
