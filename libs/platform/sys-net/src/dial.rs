//! TCP connections pinned to one network interface, so a route through
//! another interface can never carry them.
use std::{
    ffi::c_void,
    io,
    net::{IpAddr, TcpStream},
    os::fd::{FromRawFd, OwnedFd},
    time::Duration,
};

use stilra_sys_runtime::syscall::check;

const AF_INET: i32 = 2;
const AF_INET6: i32 = 10;
const SOCK_STREAM: i32 = 1;
const SOCK_CLOEXEC: i32 = 0o2_000_000;
const SOL_SOCKET: i32 = 1;
const SO_BINDTODEVICE: i32 = 25;
const SO_SNDTIMEO: i32 = 21;

unsafe extern "C" {
    fn socket(domain: i32, kind: i32, protocol: i32) -> i32;
    fn setsockopt(socket: i32, level: i32, option: i32, value: *const c_void, length: u32) -> i32;
    fn connect(socket: i32, address: *const c_void, length: u32) -> i32;
}

#[repr(C)]
struct Timeval {
    seconds: i64,
    micros: i64,
}

/// Interface index from sysfs.
fn index(interface: &str) -> io::Result<u32> {
    let path = std::path::Path::new("/sys/class/net")
        .join(interface)
        .join("ifindex");
    std::fs::read_to_string(path)?
        .trim()
        .parse()
        .map_err(|_| io::ErrorKind::InvalidData.into())
}

/// Connect to `ip`:`port` through `interface` only (`SO_BINDTODEVICE`, and
/// the interface as scope for link-local IPv6). Refusal is
/// [`io::ErrorKind::ConnectionRefused`]; `timeout` bounds the connect.
pub fn connect_on(
    ip: IpAddr,
    port: u16,
    interface: &str,
    timeout: Duration,
) -> io::Result<TcpStream> {
    if interface.is_empty() || interface.len() > 15 || interface.contains('\0') || timeout.is_zero()
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let domain = if ip.is_ipv4() { AF_INET } else { AF_INET6 };
    // SAFETY: socket takes no pointers.
    let raw = check(unsafe { socket(domain, SOCK_STREAM | SOCK_CLOEXEC, 0) })?;
    // SAFETY: a successful socket() returns a descriptor nothing else owns.
    let owned = unsafe { OwnedFd::from_raw_fd(raw) };
    let name = interface.as_bytes();
    // SAFETY: the pointer and length describe `name`, live for the call.
    check(unsafe {
        setsockopt(
            raw,
            SOL_SOCKET,
            SO_BINDTODEVICE,
            name.as_ptr().cast(),
            name.len() as u32,
        )
    })?;
    let mut limit = Timeval {
        seconds: i64::try_from(timeout.as_secs()).unwrap_or(i64::MAX),
        micros: i64::from(timeout.subsec_micros()),
    };
    if limit.seconds == 0 && limit.micros == 0 {
        limit.micros = 1;
    }
    // SAFETY: `limit` is a live timeval of the stated size.
    check(unsafe {
        setsockopt(
            raw,
            SOL_SOCKET,
            SO_SNDTIMEO,
            (&limit as *const Timeval).cast(),
            size_of::<Timeval>() as u32,
        )
    })?;
    let mut address = Vec::with_capacity(28);
    match ip {
        IpAddr::V4(v4) => {
            address.extend((AF_INET as u16).to_ne_bytes());
            address.extend(port.to_be_bytes());
            address.extend(v4.octets());
            address.extend([0; 8]);
        }
        IpAddr::V6(v6) => {
            let scope = if v6.is_unicast_link_local() {
                index(interface)?
            } else {
                0
            };
            address.extend((AF_INET6 as u16).to_ne_bytes());
            address.extend(port.to_be_bytes());
            address.extend([0; 4]);
            address.extend(v6.octets());
            address.extend(scope.to_ne_bytes());
        }
    }
    // SAFETY: `address` holds a complete sockaddr_in or sockaddr_in6 of the
    // length passed, live for the call.
    check(unsafe { connect(raw, address.as_ptr().cast(), address.len() as u32) })?;
    let clear = Timeval {
        seconds: 0,
        micros: 0,
    };
    // SAFETY: `clear` is a live timeval of the stated size; clears the connect-only SO_SNDTIMEO.
    check(unsafe {
        setsockopt(
            raw,
            SOL_SOCKET,
            SO_SNDTIMEO,
            (&clear as *const Timeval).cast(),
            size_of::<Timeval>() as u32,
        )
    })?;
    Ok(TcpStream::from(owned))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn connects_on_loopback_and_reports_refusal() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ip: IpAddr = "127.0.0.1".parse().unwrap();
        let wait = Duration::from_secs(2);
        assert_eq!(
            connect_on(ip, port, "lo", Duration::ZERO)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        match connect_on(ip, port, "lo", wait) {
            Ok(stream) => assert_eq!(stream.write_timeout().unwrap(), None),
            // Binding to a device may be refused in a sandbox.
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return,
            Err(e) => panic!("{e}"),
        }
        // Nothing listens on the tcpmux port.
        let refused = connect_on(ip, 1, "lo", wait).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::ConnectionRefused);
        assert!(connect_on(ip, port, "", wait).is_err());
    }

    /// Two linked veth ends in a private network namespace.
    #[test]
    fn a_bound_connection_never_routes_through_another_interface() {
        use std::process::Command;
        const CHILD: &str = "STILRA_DIAL_NETNS";
        let name = "dial::tests::a_bound_connection_never_routes_through_another_interface";
        if std::env::var_os(CHILD).is_some() {
            let sent = |link: &str| -> u64 {
                let out = Command::new("ip")
                    .args(["-s", "link", "show", "dev", link])
                    .output()
                    .unwrap();
                let text = String::from_utf8(out.stdout).unwrap();
                let last = text.lines().last().unwrap().to_owned();
                last.split_whitespace().nth(1).unwrap().parse().unwrap()
            };
            let ip: IpAddr = "10.9.0.5".parse().unwrap();
            let wait = Duration::from_millis(500);
            // Bound to dumb, the connection tries to leave through dumb, the
            // link that does not hold the destination's subnet, and never
            // through duma.
            let _ = connect_on(ip, 9, "dumb", wait);
            assert_eq!((sent("duma"), sent("dumb") > 0), (0, true));
            let _ = connect_on(ip, 9, "duma", wait);
            assert!(sent("duma") > 0);
            return;
        }
        let exe = std::env::current_exe().unwrap();
        let script = format!(
            "ip link add duma type veth peer name dumb && \
             ip addr add 10.9.0.1/24 dev duma && ip addr add 10.8.0.1/24 dev dumb && \
             ip link set duma up && ip link set dumb up || exit 99; \
             exec {} --exact {name} --nocapture",
            exe.display()
        );
        let Ok(status) = Command::new("unshare")
            .args(["-rn", "sh", "-c", &script])
            .env(CHILD, "1")
            .status()
        else {
            return;
        };
        // 99, or no namespaces at all (1): skipped like the nft test.
        if matches!(status.code(), Some(99) | Some(1)) {
            return;
        }
        assert!(status.success());
    }
}
