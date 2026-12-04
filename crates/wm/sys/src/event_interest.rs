use super::*;
impl Poll {
    pub fn unwatch(&self, fd: BorrowedFd) -> io::Result<()> {
        // SAFETY: both descriptors remain live. EPOLL_CTL_DEL ignores event.
        unsafe {
            result(epoll_ctl(
                self.0.as_raw_fd(),
                2,
                fd.as_raw_fd(),
                std::ptr::null_mut(),
            ))?
        };
        Ok(())
    }

    pub fn interest(&self, fd: BorrowedFd, token: u64, read: bool, write: bool) -> io::Result<()> {
        let mut event = Event {
            flags: u32::from(read) | if write { 4 } else { 0 },
            token,
        };
        // SAFETY: descriptors remain live and event is initialized for EPOLL_CTL_MOD.
        unsafe { result(epoll_ctl(self.0.as_raw_fd(), 3, fd.as_raw_fd(), &mut event))? };
        Ok(())
    }
}
