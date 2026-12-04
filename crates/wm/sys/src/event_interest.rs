use super::*;
impl Poll {
    /// Register or update a service descriptor, including sysfs priority events.
    pub fn watch_service(
        &self,
        fd: BorrowedFd,
        token: u64,
        read: bool,
        write: bool,
        priority: bool,
    ) -> io::Result<()> {
        let mut event = Event {
            flags: u32::from(read) | (u32::from(priority) << 1) | (u32::from(write) << 2),
            token,
        };

        // SAFETY: fd stays open and event is initialized for both epoll operations.
        unsafe {
            if epoll_ctl(self.0.as_raw_fd(), 3, fd.as_raw_fd(), &mut event) == 0 {
                return Ok(());
            }

            let error = io::Error::last_os_error();

            if error.kind() != io::ErrorKind::NotFound {
                return Err(error);
            }

            result(epoll_ctl(self.0.as_raw_fd(), 1, fd.as_raw_fd(), &mut event))?;
        }

        Ok(())
    }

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
