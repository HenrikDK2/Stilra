use std::{
    ffi::c_void,
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
};

use stilra_sys::syscall::check;

const AF_NETLINK: u16 = 16;
const SOCK_RAW: i32 = 3;
const SOCK_NONBLOCK: i32 = 0o4000;
const SOCK_CLOEXEC: i32 = 0o2000000;
const NETLINK_KOBJECT_UEVENT: i32 = 15;
const UDEV_GROUP: u32 = 2;
const MSG_TRUNC: i32 = 0x20;
const ENOBUFS: i32 = 105;

#[repr(C)]
#[derive(Default)]
struct NetlinkAddress {
    family: u16,
    padding: u16,
    port_id: u32,
    groups: u32,
}

unsafe extern "C" {
    fn socket(domain: i32, socket_type: i32, protocol: i32) -> i32;
    fn bind(fd: i32, address: *const NetlinkAddress, length: u32) -> i32;
    fn recvfrom(
        fd: i32,
        buffer: *mut c_void,
        length: usize,
        flags: i32,
        sender: *mut NetlinkAddress,
        sender_length: *mut u32,
    ) -> isize;
}

/// Readiness for DRM events after udev has processed its rules.
///
/// Subscribe before enumerating cards, then watch the descriptor for readiness.
///
/// ```no_run
/// use std::os::fd::AsFd;
/// use stilra_sys::event::Poll;
/// use stilra_sys_display::device::DrmMonitor;
///
/// let monitor = DrmMonitor::subscribe()?;
/// let poll = Poll::new()?;
/// poll.watch(monitor.as_fd(), 0)?;
/// let mut cards = stilra_sys_display::device::cards()?;
/// if poll.wait()? == 0 && monitor.changed()? {
///     cards = stilra_sys_display::device::cards()?;
/// }
/// println!("{} DRM cards", cards.len());
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct DrmMonitor(OwnedFd);

impl DrmMonitor {
    pub fn subscribe() -> io::Result<Self> {
        // SAFETY: socket takes three integers and returns a fresh descriptor on success.
        let fd = check(unsafe {
            socket(
                i32::from(AF_NETLINK),
                SOCK_RAW | SOCK_NONBLOCK | SOCK_CLOEXEC,
                NETLINK_KOBJECT_UEVENT,
            )
        })?;
        // SAFETY: socket transferred ownership of the fresh descriptor.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let address = NetlinkAddress {
            family: AF_NETLINK,
            groups: UDEV_GROUP,
            ..NetlinkAddress::default()
        };

        // SAFETY: the live socket and initialized sockaddr_nl are valid for the call.
        check(unsafe { bind(fd.as_raw_fd(), &address, size_of::<NetlinkAddress>() as u32) })?;

        Ok(Self(fd))
    }

    /// Consume pending notifications and report whether to rescan DRM devices.
    pub fn changed(&self) -> io::Result<bool> {
        let mut buffer = [0u8; 8192];
        let mut changed = false;

        // Cap the batch so a busy device cannot starve the startup event loop.
        for _ in 0..64 {
            let mut sender = NetlinkAddress::default();
            let mut sender_length = size_of::<NetlinkAddress>() as u32;

            // SAFETY: the socket is live and each output points to writable storage.
            let received = unsafe {
                recvfrom(
                    self.0.as_raw_fd(),
                    buffer.as_mut_ptr().cast(),
                    buffer.len(),
                    MSG_TRUNC,
                    &mut sender,
                    &mut sender_length,
                )
            };

            if received < 0 {
                let error = io::Error::last_os_error();

                match error.kind() {
                    io::ErrorKind::WouldBlock => return Ok(changed),
                    io::ErrorKind::Interrupted => continue,
                    _ if error.raw_os_error() == Some(ENOBUFS) => changed = true,
                    _ => return Err(error),
                }
            } else if sender.groups == UDEV_GROUP {
                // A truncated datagram could have been a DRM notification.
                changed |= buffer.get(..received as usize).is_none_or(is_drm_event);
            }
        }

        Ok(changed)
    }
}

impl AsFd for DrmMonitor {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

fn is_drm_event(message: &[u8]) -> bool {
    // The udev multicast header carries a network-order signature followed by
    // native-order lengths. The properties are NUL-delimited key=value strings.
    if !message.starts_with(b"libudev\0\xfe\xed\xca\xfe") {
        return false;
    }

    let Some(offset) = message.get(16..20).and_then(|bytes| bytes.try_into().ok()) else {
        return false;
    };

    let offset = u32::from_ne_bytes(offset) as usize;

    if offset < 40 {
        return false;
    }

    message.get(offset..).is_some_and(|properties| {
        properties
            .split(|&byte| byte == 0)
            .any(|p| p == b"SUBSYSTEM=drm")
    })
}
