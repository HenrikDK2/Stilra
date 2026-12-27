//! Read-only rtnetlink: link and address notifications, and a neighbor table dump.
//!
//! Both sockets need no privilege. The notification socket is a descriptor to
//! hand to an epoll set, so a quiet system costs no wakeups.
use std::{
    ffi::c_void,
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
};

use stilra_sys_runtime::syscall::check;

mod parse;
pub use parse::{DELAY, LinkEvent, Neighbor, PROBE, REACHABLE, STALE, link_events, neighbors};

const AF_NETLINK: u16 = 16;
const SOCK_RAW: i32 = 3;
const SOCK_NONBLOCK: i32 = 0o4000;
const SOCK_CLOEXEC: i32 = 0o2000000;
const NETLINK_ROUTE: i32 = 0;
const GROUP_LINK: u32 = 0x1;
const GROUP_IPV4_ADDRESS: u32 = 0x10;
const GROUP_IPV6_ADDRESS: u32 = 0x100;
const MSG_TRUNC: i32 = 0x20;
const ENOBUFS: i32 = 105;

const RTM_GETNEIGH: u16 = 30;
const REQUEST: u16 = 1;
const DUMP: u16 = 0x300;
const ERROR: u16 = 2;
const DONE: u16 = 3;
const HEADER: usize = 16;
const NEIGHBOR_MESSAGE: usize = 12;

/// A dump larger than this is a runaway table, not a member list.
pub const MAX_DUMP: usize = 1 << 20;

#[repr(C)]
#[derive(Default)]
struct Address {
    family: u16,
    padding: u16,
    port: u32,
    groups: u32,
}

unsafe extern "C" {
    fn socket(domain: i32, kind: i32, protocol: i32) -> i32;
    fn bind(fd: i32, address: *const Address, length: u32) -> i32;
    fn send(fd: i32, buf: *const u8, len: usize, flags: i32) -> isize;
    fn recvfrom(
        fd: i32,
        buffer: *mut c_void,
        length: usize,
        flags: i32,
        sender: *mut Address,
        sender_length: *mut u32,
    ) -> isize;
}

fn is_kernel_sender(sender: &Address, sender_length: u32) -> bool {
    sender_length as usize >= size_of::<Address>()
        && sender.family == AF_NETLINK
        && sender.port == 0
}

fn open(extra: i32) -> io::Result<OwnedFd> {
    // SAFETY: socket takes three integers and returns a fresh descriptor.
    let fd = check(unsafe {
        socket(
            i32::from(AF_NETLINK),
            SOCK_RAW | SOCK_CLOEXEC | extra,
            NETLINK_ROUTE,
        )
    })?;
    // SAFETY: socket transferred ownership of the fresh descriptor.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Link and address change notifications as raw netlink messages.
///
/// ```no_run
/// use stilra_sys_net::netlink::RouteMonitor;
///
/// let monitor = RouteMonitor::subscribe()?;
/// let mut messages = Vec::new();
/// monitor.drain(&mut messages)?; // after epoll reports readiness
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct RouteMonitor(OwnedFd);

impl RouteMonitor {
    pub fn subscribe() -> io::Result<Self> {
        let fd = open(SOCK_NONBLOCK)?;
        let address = Address {
            family: AF_NETLINK,
            groups: GROUP_LINK | GROUP_IPV4_ADDRESS | GROUP_IPV6_ADDRESS,
            ..Address::default()
        };
        // SAFETY: the live socket and an initialized sockaddr_nl are valid for the call.
        check(unsafe { bind(fd.as_raw_fd(), &address, size_of::<Address>() as u32) })?;
        Ok(Self(fd))
    }

    /// Append every pending message to `out`, bounded. Returns true when the
    /// kernel dropped notifications, so the caller must rescan.
    pub fn drain(&self, out: &mut Vec<u8>) -> io::Result<bool> {
        let mut lost = false;
        let mut buffer = [0u8; 8192];
        for _ in 0..64 {
            let mut sender = Address::default();
            let mut sender_length = size_of::<Address>() as u32;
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
                    io::ErrorKind::WouldBlock => return Ok(lost),
                    io::ErrorKind::Interrupted => continue,
                    _ if error.raw_os_error() == Some(ENOBUFS) => lost = true,
                    _ => return Err(error),
                }
            } else if !is_kernel_sender(&sender, sender_length) {
                continue;
            } else if received as usize > buffer.len() {
                lost = true;
            } else if out.len() + received as usize <= MAX_DUMP {
                out.extend_from_slice(&buffer[..received as usize]);
            } else {
                lost = true;
            }
        }
        Ok(lost)
    }
}

impl AsFd for RouteMonitor {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

/// Dump the kernel's neighbor table (ARP and NDP) as raw netlink messages.
///
/// The reply is a sequence of `RTM_NEWNEIGH` messages in kernel order. The
/// kernel always ends a dump, so a blocking socket cannot hang here.
pub fn dump_neighbors() -> io::Result<Vec<u8>> {
    let fd = open(0)?;
    let mut request = [0u8; HEADER + NEIGHBOR_MESSAGE];
    let length = request.len() as u32;
    request[0..4].copy_from_slice(&length.to_ne_bytes());
    request[4..6].copy_from_slice(&RTM_GETNEIGH.to_ne_bytes());
    request[6..8].copy_from_slice(&(REQUEST | DUMP).to_ne_bytes());
    request[8..12].copy_from_slice(&1u32.to_ne_bytes());
    // SAFETY: the request is a live, fully initialized buffer.
    check(unsafe { send(fd.as_raw_fd(), request.as_ptr().cast(), request.len(), 0) } as i32)?;

    let mut out = Vec::new();
    let mut buffer = vec![0u8; 32 * 1024];
    loop {
        let mut sender = Address::default();
        let mut sender_length = size_of::<Address>() as u32;
        // SAFETY: the socket is live and each output points to writable storage.
        let received = unsafe {
            recvfrom(
                fd.as_raw_fd(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                0,
                &mut sender,
                &mut sender_length,
            )
        };
        if received < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        if !is_kernel_sender(&sender, sender_length) {
            continue;
        }
        let chunk = &buffer[..received as usize];
        if out.len() + chunk.len() > MAX_DUMP {
            return Err(io::Error::other("neighbor table too large"));
        }
        out.extend_from_slice(chunk);
        match terminator(chunk) {
            Some(ERROR) => return Err(io::Error::other("neighbor dump refused")),
            Some(_) => return Ok(out),
            None => {}
        }
    }
}

/// The type of a final DONE or ERROR message in this datagram.
fn terminator(datagram: &[u8]) -> Option<u16> {
    let mut at = 0;
    while let Some(header) = datagram.get(at..at + HEADER) {
        let length = u32::from_ne_bytes(header[0..4].try_into().ok()?) as usize;
        let kind = u16::from_ne_bytes(header[4..6].try_into().ok()?);
        if matches!(kind, DONE | ERROR) {
            return Some(kind);
        }
        if length < HEADER {
            return Some(ERROR);
        }
        at += length.next_multiple_of(4);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(kind: u16) -> Vec<u8> {
        let mut bytes = vec![0u8; HEADER];
        bytes[0..4].copy_from_slice(&(HEADER as u32).to_ne_bytes());
        bytes[4..6].copy_from_slice(&kind.to_ne_bytes());
        bytes
    }

    #[test]
    fn dump_ends_at_done_or_error_and_rejects_malformed_lengths() {
        let mut data = message(28);
        assert_eq!(terminator(&data), None);
        data.extend(message(DONE));
        assert_eq!(terminator(&data), Some(DONE));
        assert_eq!(terminator(&message(ERROR)), Some(ERROR));
        let mut broken = message(28);
        broken[0..4].copy_from_slice(&3u32.to_ne_bytes());
        assert_eq!(terminator(&broken), Some(ERROR));
    }

    #[test]
    fn the_local_neighbor_table_dump_completes() {
        let bytes = dump_neighbors().unwrap();
        assert!(terminator(&bytes).is_some());
    }

    #[test]
    fn monitor_reads_nothing_when_quiet() {
        let monitor = RouteMonitor::subscribe().unwrap();
        let mut out = Vec::new();
        assert!(!monitor.drain(&mut out).unwrap());
    }

    #[test]
    fn rejects_non_kernel_and_truncated_netlink_senders() {
        let valid_len = size_of::<Address>() as u32;
        let kernel = Address {
            family: AF_NETLINK,
            padding: 0,
            port: 0,
            groups: GROUP_LINK,
        };
        assert!(is_kernel_sender(&kernel, valid_len));
        assert!(!is_kernel_sender(
            &Address {
                port: 1234,
                ..kernel
            },
            valid_len
        ));
        assert!(!is_kernel_sender(
            &Address {
                family: 0,
                ..kernel
            },
            valid_len
        ));
        assert!(!is_kernel_sender(&kernel, valid_len - 1));
    }
}
