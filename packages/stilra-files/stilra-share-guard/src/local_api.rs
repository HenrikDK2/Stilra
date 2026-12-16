//! Trust checks before the guard talks to ZeroTier's local API. The API
//! answers on a loopback TCP port that any local user can bind while
//! zerotier-one is stopped, so the guard sends the root token only to a
//! listener that root owns, and accepts only ZeroTier tap names.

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
}
