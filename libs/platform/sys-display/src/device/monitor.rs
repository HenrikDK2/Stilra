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
const SOL_SOCKET: i32 = 1;
const SO_PASSCRED: i32 = 16;
const SCM_CREDENTIALS: i32 = 2;
const MSG_CTRUNC: i32 = 0x8;
const MSG_TRUNC: i32 = 0x20;
const ENOBUFS: i32 = 105;
const CONTROL_HEADER_SIZE: usize = 16;
const CONTROL_ALIGNMENT: usize = 8;
const CONTROL_SIZE: usize = align(CONTROL_HEADER_SIZE) + align(size_of::<Ucred>()) + 32;

const fn align(length: usize) -> usize {
    (length + CONTROL_ALIGNMENT - 1) & !(CONTROL_ALIGNMENT - 1)
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct NetlinkAddress {
    family: u16,
    padding: u16,
    port_id: u32,
    groups: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Ucred {
    pid: i32,
    uid: u32,
    gid: u32,
}

#[repr(C)]
struct IoVec {
    ptr: *mut c_void,
    len: usize,
}

#[repr(C)]
struct MessageHeader {
    name: *mut c_void,
    name_len: u32,
    iov: *mut IoVec,
    iov_len: usize,
    control: *mut c_void,
    control_len: usize,
    flags: i32,
}

#[repr(C, align(8))]
struct ControlBuffer([u8; CONTROL_SIZE]);

const _: () = {
    assert!(size_of::<MessageHeader>() == 56);
    assert!(align_of::<MessageHeader>() == CONTROL_ALIGNMENT);
    assert!(size_of::<IoVec>() == 16);
    assert!(size_of::<Ucred>() == 12);
};

unsafe extern "C" {
    fn socket(domain: i32, socket_type: i32, protocol: i32) -> i32;
    fn bind(fd: i32, address: *const NetlinkAddress, length: u32) -> i32;
    fn setsockopt(fd: i32, level: i32, option: i32, value: *const c_void, length: u32) -> i32;
    fn recvmsg(fd: i32, message: *mut MessageHeader, flags: i32) -> isize;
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
        let pass_cred: i32 = 1;

        // SAFETY: pass_cred is a live initialized i32 for SO_PASSCRED.
        check(unsafe {
            setsockopt(
                fd.as_raw_fd(),
                SOL_SOCKET,
                SO_PASSCRED,
                (&pass_cred as *const i32).cast(),
                size_of::<i32>() as u32,
            )
        })?;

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
        self.drain(is_drm_event)
    }

    fn drain(&self, matches: impl Fn(&[u8]) -> bool) -> io::Result<bool> {
        let mut buffer = [0u8; 8192];
        let mut changed = false;

        // Cap the batch so a busy device cannot starve the startup event loop.
        for _ in 0..64 {
            let mut sender = NetlinkAddress::default();
            let mut control = ControlBuffer([0; CONTROL_SIZE]);
            let mut iov = IoVec {
                ptr: buffer.as_mut_ptr().cast(),
                len: buffer.len(),
            };
            let mut header = MessageHeader {
                name: (&mut sender as *mut NetlinkAddress).cast(),
                name_len: size_of::<NetlinkAddress>() as u32,
                iov: &mut iov,
                iov_len: 1,
                control: control.0.as_mut_ptr().cast(),
                control_len: CONTROL_SIZE,
                flags: 0,
            };

            // SAFETY: the socket is live and each buffer in header is writable for its stated length.
            let received = unsafe { recvmsg(self.0.as_raw_fd(), &mut header, MSG_TRUNC) };

            if received < 0 {
                let error = io::Error::last_os_error();

                match error.kind() {
                    io::ErrorKind::WouldBlock => return Ok(changed),
                    io::ErrorKind::Interrupted => continue,
                    _ if error.raw_os_error() == Some(ENOBUFS) => changed = true,
                    _ => return Err(error),
                }
            } else {
                let ctrunc = header.flags & MSG_CTRUNC != 0;
                let control_len = header.control_len.min(CONTROL_SIZE);
                let creds = parse_credentials(&control.0[..control_len]);

                if is_trusted_udev_sender(&sender, header.name_len, creds, ctrunc) {
                    // A truncated datagram could have been a DRM notification.
                    changed |= buffer.get(..received as usize).is_none_or(&matches);
                }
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

fn is_trusted_udev_sender(
    sender: &NetlinkAddress,
    sender_len: u32,
    creds: Option<Ucred>,
    ctrunc: bool,
) -> bool {
    !ctrunc
        && sender_len as usize >= size_of::<NetlinkAddress>()
        && sender.family == AF_NETLINK
        && sender.groups == UDEV_GROUP
        && creds.is_some_and(|cred| cred.uid == 0)
}

fn parse_credentials(control: &[u8]) -> Option<Ucred> {
    let mut offset = 0;

    while offset + CONTROL_HEADER_SIZE <= control.len() {
        let message_len = usize::from_ne_bytes(control[offset..offset + 8].try_into().ok()?);

        if message_len < CONTROL_HEADER_SIZE || offset.checked_add(message_len)? > control.len() {
            break;
        }

        let level = i32::from_ne_bytes(control[offset + 8..offset + 12].try_into().ok()?);
        let kind = i32::from_ne_bytes(control[offset + 12..offset + 16].try_into().ok()?);

        if level == SOL_SOCKET && kind == SCM_CREDENTIALS {
            let payload = control.get(offset + CONTROL_HEADER_SIZE..offset + message_len)?;

            if payload.len() >= size_of::<Ucred>() {
                return Some(Ucred {
                    pid: i32::from_ne_bytes(payload[0..4].try_into().ok()?),
                    uid: u32::from_ne_bytes(payload[4..8].try_into().ok()?),
                    gid: u32::from_ne_bytes(payload[8..12].try_into().ok()?),
                });
            }
        }

        offset = offset.checked_add(align(message_len))?;
    }

    None
}

/// Trusted udev changes to AC supplies and batteries.
pub struct PowerSupplyMonitor(DrmMonitor);

impl PowerSupplyMonitor {
    pub fn subscribe() -> io::Result<Self> {
        DrmMonitor::subscribe().map(Self)
    }
    pub fn changed(&self) -> io::Result<bool> {
        self.0.drain(|event| subsystem(event, b"power_supply"))
    }
}
impl AsFd for PowerSupplyMonitor {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

fn is_drm_event(message: &[u8]) -> bool {
    subsystem(message, b"drm")
}

fn subsystem(message: &[u8], name: &[u8]) -> bool {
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
            .any(|p| p.strip_prefix(b"SUBSYSTEM=") == Some(name))
    })
}

#[cfg(test)]
mod tests;
