use std::{
    ffi::{c_char, c_int, c_void},
    io,
    os::fd::{AsFd, BorrowedFd},
    ptr::{self, NonNull},
};

#[link(name = "udev")]
unsafe extern "C" {
    fn udev_new() -> *mut c_void;
    fn udev_unref(udev: *mut c_void) -> *mut c_void;
    fn udev_monitor_new_from_netlink(udev: *mut c_void, name: *const c_char) -> *mut c_void;
    fn udev_monitor_unref(monitor: *mut c_void) -> *mut c_void;
    fn udev_monitor_filter_add_match_subsystem_devtype(
        monitor: *mut c_void,
        subsystem: *const c_char,
        devtype: *const c_char,
    ) -> c_int;
    fn udev_monitor_enable_receiving(monitor: *mut c_void) -> c_int;
    fn udev_monitor_get_fd(monitor: *mut c_void) -> c_int;
    fn udev_monitor_receive_device(monitor: *mut c_void) -> *mut c_void;
    fn udev_device_unref(device: *mut c_void) -> *mut c_void;
}

/// Readiness for DRM events after udev has processed its rules.
///
/// Create with `DrmMonitor::new()?` before enumerating cards. Watch its
/// descriptor and call `drain()` before rescanning on readiness.
pub struct DrmMonitor(NonNull<c_void>);

impl DrmMonitor {
    pub fn new() -> io::Result<Self> {
        // SAFETY: udev_new takes no arguments and returns a fresh reference or null.
        let udev = NonNull::new(unsafe { udev_new() }).ok_or_else(io::Error::last_os_error)?;

        // SAFETY: both arguments are live for the call. A successful monitor retains udev.
        let monitor = unsafe { udev_monitor_new_from_netlink(udev.as_ptr(), c"udev".as_ptr()) };
        let monitor = NonNull::new(monitor)
            .map(Self)
            .ok_or_else(io::Error::last_os_error);
        // SAFETY: this releases the fresh reference from udev_new.
        unsafe { udev_unref(udev.as_ptr()) };

        let monitor = monitor?;
        // SAFETY: this configures the live monitor for all device types in the DRM subsystem.
        check(unsafe {
            udev_monitor_filter_add_match_subsystem_devtype(
                monitor.0.as_ptr(),
                c"drm".as_ptr(),
                ptr::null(),
            )
        })?;
        // SAFETY: the monitor is live and its filter has been set.
        check(unsafe { udev_monitor_enable_receiving(monitor.0.as_ptr()) })?;

        Ok(monitor)
    }

    pub fn drain(&mut self) {
        loop {
            // SAFETY: the monitor is live and nonblocking.
            let device = unsafe { udev_monitor_receive_device(self.0.as_ptr()) };

            if device.is_null() {
                break;
            }

            // SAFETY: this releases the reference received in this iteration.
            unsafe { udev_device_unref(device) };
        }
    }
}

impl AsFd for DrmMonitor {
    fn as_fd(&self) -> BorrowedFd<'_> {
        // SAFETY: the live monitor holds its initialized socket open for this borrow.
        unsafe { BorrowedFd::borrow_raw(udev_monitor_get_fd(self.0.as_ptr())) }
    }
}

impl Drop for DrmMonitor {
    fn drop(&mut self) {
        // SAFETY: this releases the owned monitor reference.
        unsafe { udev_monitor_unref(self.0.as_ptr()) };
    }
}

fn check(result: c_int) -> io::Result<()> {
    if result < 0 {
        return Err(io::Error::from_raw_os_error(-result));
    }

    Ok(())
}
