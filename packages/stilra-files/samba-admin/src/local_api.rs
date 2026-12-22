//! Trust checks before the guard talks to ZeroTier's local API. The API
//! answers on a loopback TCP port that any local user can bind while
//! zerotier-one is stopped, so the guard sends the root token only to a
//! listener that root owns, and accepts only ZeroTier tap names.

use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};

const PORT: &str = "/var/lib/zerotier-one/zerotier-one.port";
const TOKEN: &str = "/var/lib/zerotier-one/authtoken.secret";
const REPLY_LIMIT: u64 = 1 << 20;

/// What asking ZeroTier for the joined networks came to.
pub enum Networks {
    /// No service, no token or a listener root does not own.
    Absent,
    /// ZeroTier answers but cannot be read.
    Unreadable,
    /// The body of `GET /network`.
    Listed(Vec<u8>),
}

/// Asks the local ZeroTier service for its networks. The token goes only to a listener, and
/// then only to a peer, that root owns.
pub fn networks() -> Networks {
    let Some(stream) = connect() else {
        return Networks::Absent;
    };
    let Ok(token) = std::fs::read_to_string(TOKEN) else {
        return Networks::Absent;
    };

    request(stream, token.trim()).map_or(Networks::Unreadable, Networks::Listed)
}

fn tables() -> [String; 2] {
    ["/proc/net/tcp", "/proc/net/tcp6"]
        .map(|path| std::fs::read_to_string(path).unwrap_or_default())
}

fn connect() -> Option<TcpStream> {
    let port = port(std::fs::read_to_string(PORT).ok().as_deref());
    trusted(&tables().each_ref().map(String::as_str), port).then_some(())?;
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let stream = TcpStream::connect_timeout(&address, Duration::from_secs(2)).ok()?;
    let (local, peer) = (stream.local_addr().ok()?, stream.peer_addr().ok()?);

    trusted_peer(&tables().each_ref().map(String::as_str), local, peer).then_some(stream)
}

fn request(mut stream: TcpStream, token: &str) -> Option<Vec<u8>> {
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    let request =
        format!("GET /network HTTP/1.0\r\nHost: 127.0.0.1\r\nX-ZT1-Auth: {token}\r\n\r\n");
    stream.write_all(request.as_bytes()).ok()?;
    let mut reply = Vec::new();
    stream.take(REPLY_LIMIT).read_to_end(&mut reply).ok()?;
    let split = reply.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&reply[..split]).ok()?;
    head.lines().next()?.contains(" 200 ").then_some(())?;

    Some(reply[split + 4..].to_vec())
}

/// ZeroTier's default API port.
pub const DEFAULT_PORT: u16 = 9993;

/// The port in `zerotier-one.port`; the default when missing or invalid.
pub fn port(file: Option<&str>) -> u16 {
    file.and_then(|text| text.trim().parse().ok())
        .filter(|port| *port != 0)
        .unwrap_or(DEFAULT_PORT)
}

/// Loopback or wildcard: where a local client reaches a listener.
fn local(address: &str) -> bool {
    matches!(
        address,
        "0100007F"
            | "00000000"
            | "00000000000000000000000001000000"
            | "00000000000000000000000000000000"
    ) || address.starts_with("0000000000000000FFFF00000100007F")
}

/// Whether `/proc/net/tcp` (or `tcp6`) text lists listeners on `port` and
/// every one of them belongs to uid 0. `None` when there is no listener
/// reachable from loopback. One non-root listener on the port fails it,
/// because the kernel may hand the connection to either.
pub fn root_listener(table: &str, port: u16) -> Option<bool> {
    let mut found = false;
    for line in table.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [_, local_address, _, state, _, _, _, uid, ..] = fields[..] else {
            continue;
        };
        let Some((address, number)) = local_address.split_once(':') else {
            continue;
        };
        if state != "0A" || u16::from_str_radix(number, 16) != Ok(port) {
            continue;
        }
        if uid != "0" {
            return Some(false);
        }
        found |= local(address);
    }
    found.then_some(true)
}

/// Whether the tables show a root-owned local listener on `port` and no
/// other owner. Pass the text of `/proc/net/tcp` and `/proc/net/tcp6`.
pub fn trusted(tables: &[&str], port: u16) -> bool {
    let mut any = false;
    for table in tables {
        match root_listener(table, port) {
            Some(true) => any = true,
            Some(false) => return false,
            None => {}
        }
    }
    any
}

/// Whether `/proc/net/tcp` (or `tcp6`) shows an established server socket for
/// the connected loopback `local <-> peer` pair owned by uid 0 (and no non-root
/// socket for that pair). Verifying the connected peer closes the TOCTOU window
/// between checking the listener and sending `X-ZT1-Auth`.
pub fn trusted_peer(
    tables: &[&str],
    local: std::net::SocketAddr,
    peer: std::net::SocketAddr,
) -> bool {
    let mut found = false;
    for table in tables {
        for line in table.lines().skip(1) {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let [_, local_address, rem_address, state, _, _, _, uid, ..] = fields[..] else {
                continue;
            };
            if state != "01" {
                continue;
            }
            if !addr_matches(local_address, peer) || !addr_matches(rem_address, local) {
                continue;
            }
            if uid != "0" {
                return false;
            }
            found = true;
        }
    }
    found
}

fn addr_matches(entry: &str, expected: std::net::SocketAddr) -> bool {
    let Some((address, port)) = entry.split_once(':') else {
        return false;
    };
    if u16::from_str_radix(port, 16) != Ok(expected.port()) {
        return false;
    }
    match expected.ip() {
        std::net::IpAddr::V4(v4) => {
            let hex = format!("{:08X}", u32::from_ne_bytes(v4.octets()));
            address == hex || address == format!("0000000000000000FFFF0000{hex}")
        }
        std::net::IpAddr::V6(v6) => {
            let o = v6.octets();
            let hex = format!(
                "{:08X}{:08X}{:08X}{:08X}",
                u32::from_ne_bytes([o[0], o[1], o[2], o[3]]),
                u32::from_ne_bytes([o[4], o[5], o[6], o[7]]),
                u32::from_ne_bytes([o[8], o[9], o[10], o[11]]),
                u32::from_ne_bytes([o[12], o[13], o[14], o[15]]),
            );
            address == hex
        }
    }
}

/// ZeroTier names its taps `zt` plus up to 13 letters and digits.
pub fn tap(name: &str) -> bool {
    name.strip_prefix("zt").is_some_and(|rest| {
        (1..=13).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n";

    fn row(address: &str, port: u16, state: &str, uid: u32) -> String {
        format!(
            "   0: {address}:{port:04X} 00000000:0000 {state} 00000000:00000000 00:00000000 00000000 {uid:5}        0 12345 1 0000\n"
        )
    }

    #[test]
    fn port_file_with_fallback() {
        assert_eq!(port(Some("9994\n")), 9994);
        assert_eq!(port(Some("junk")), DEFAULT_PORT);
        assert_eq!(port(Some("0")), DEFAULT_PORT);
        assert_eq!(port(None), DEFAULT_PORT);
    }

    #[test]
    fn only_root_listeners_are_trusted() {
        let root = format!("{HEAD}{}", row("0100007F", 9993, "0A", 0));
        let user = format!("{HEAD}{}", row("0100007F", 9993, "0A", 1000));
        let both = format!("{root}{}", row("00000000", 9993, "0A", 1000));
        assert!(trusted(&[&root], 9993));
        assert!(!trusted(&[&user], 9993));
        assert!(!trusted(&[&both], 9993));
        assert!(!trusted(&[&root], 9994));
        assert!(!trusted(&[HEAD], 9993));
        // A user listener on the IPv6 table spoils a root IPv4 one.
        assert!(!trusted(&[&root, &user], 9993));
    }

    #[test]
    fn connections_and_other_addresses_do_not_count() {
        let connected = format!("{HEAD}{}", row("0100007F", 9993, "01", 0));
        let remote = format!("{HEAD}{}", row("0A00000A", 9993, "0A", 0));
        assert!(!trusted(&[&connected], 9993));
        assert!(!trusted(&[&remote], 9993));
        let six = format!(
            "{HEAD}{}",
            row("00000000000000000000000001000000", 9993, "0A", 0)
        );
        assert!(trusted(&[&six], 9993));
    }

    #[test]
    fn only_zerotier_taps() {
        assert!(tap("ztabc123"));
        assert!(tap("ztyqzc7q4a"));
        for name in ["wlp2s0", "eth0", "zt", "ztwlan0-x", "zt0123456789abcd", ""] {
            assert!(!tap(name), "{name}");
        }
    }

    #[test]
    fn established_peer_must_belong_to_root() {
        use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

        let local = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 45000);
        let peer = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9993);
        let est = |l_addr: &str, l_port: u16, r_addr: &str, r_port: u16, state: &str, uid: u32| {
            format!(
                "   0: {l_addr}:{l_port:04X} {r_addr}:{r_port:04X} {state} 00000000:00000000 00:00000000 00000000 {uid:5}        0 12345 1 0000\n"
            )
        };

        let root_v4 = format!(
            "{HEAD}{}",
            est("0100007F", 9993, "0100007F", 45000, "01", 0)
        );
        let user_v4 = format!(
            "{HEAD}{}",
            est("0100007F", 9993, "0100007F", 45000, "01", 1000)
        );
        let listen_v4 = format!(
            "{HEAD}{}",
            est("0100007F", 9993, "0100007F", 45000, "0A", 0)
        );
        let mapped_v6 = format!(
            "{HEAD}{}",
            est(
                "0000000000000000FFFF00000100007F",
                9993,
                "0000000000000000FFFF00000100007F",
                45000,
                "01",
                0
            )
        );

        assert!(trusted_peer(&[&root_v4], local, peer));
        assert!(trusted_peer(&[HEAD, &mapped_v6], local, peer));
        assert!(!trusted_peer(&[&user_v4], local, peer));
        assert!(!trusted_peer(&[&root_v4, &user_v4], local, peer));
        assert!(!trusted_peer(&[&listen_v4], local, peer));
        assert!(!trusted_peer(&[HEAD], local, peer));

        let local6 = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 45000);
        let peer6 = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 9993);
        let root_v6 = format!(
            "{HEAD}{}",
            est(
                "00000000000000000000000001000000",
                9993,
                "00000000000000000000000001000000",
                45000,
                "01",
                0
            )
        );
        assert!(trusted_peer(&[&root_v6], local6, peer6));
    }
}
