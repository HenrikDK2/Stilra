//! Reads the networks ZeroTier joined and names members by their addresses.
//!
//! zerotier-one keeps each joined network's configuration in
//! `networks.d/<16 hex>.conf` and rewrites the file in place whenever the
//! controller sends a different one, after it applied the new one.

pub use stilra_network_api::zerotier::{mac, node};

/// ZeroTier names its taps `zt` plus up to 13 letters and digits.
#[inline]
pub fn tap(name: &str) -> bool {
    name.strip_prefix("zt").is_some_and(|rest| {
        (1..=13).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}

/// The network a `networks.d` entry configures; not `<id>.local.conf`.
#[inline]
pub fn config_network(name: &str) -> Option<u64> {
    let id = name.strip_suffix(".conf")?;
    (id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u64::from_str_radix(id, 16).ok())?
}

/// Whether a saved configuration says PRIVATE (`t=0`) or PUBLIC (`t=1`).
/// The file is a ZeroTier dictionary: one `key=value` per line, with line
/// breaks inside values escaped, and integers in hex. `None` when the type
/// is missing, as in the placeholder written on join.
#[inline]
pub fn config_private(bytes: &[u8]) -> Option<bool> {
    let line = bytes
        .split(|b| *b == b'\n')
        .find_map(|l| l.strip_prefix(b"t="))?;
    match u64::from_str_radix(std::str::from_utf8(line).ok()?.trim_end_matches('\r'), 16).ok()? {
        0 => Some(true),
        1 => Some(false),
        _ => None,
    }
}

/// The active bridge flag of a network specialist (ZeroTier's
/// `ZT_NETWORKCONFIG_SPECIALIST_TYPE_ACTIVE_BRIDGE`).
const ACTIVE_BRIDGE: u64 = 0x0000_0200_0000_0000;

/// Whether a saved configuration names any active bridge: the `S` value is
/// big-endian 64-bit specialists, escaped with `\0 \r \n \\ \e`. An
/// unreadable value counts as bridged, so it never identifies devices.
#[inline]
pub fn config_bridged(bytes: &[u8]) -> bool {
    let Some(value) = bytes
        .split(|b| *b == b'\n')
        .find_map(|l| l.strip_prefix(b"S="))
    else {
        return false;
    };

    let mut chunk = [0u8; 8];
    let mut len = 0usize;
    let mut escaped = value.iter();
    while let Some(byte) = escaped.next() {
        let decoded = match (byte, escaped.as_slice().first()) {
            (b'\\', Some(next)) => {
                escaped.next();
                match next {
                    b'0' => 0,
                    b'r' => b'\r',
                    b'n' => b'\n',
                    b'e' => b'=',
                    b'\\' => b'\\',
                    _ => return true,
                }
            }
            (b'\\', None) => return true,
            (byte, _) => *byte,
        };

        chunk[len] = decoded;
        len += 1;
        if len == 8 {
            if u64::from_be_bytes(chunk) & ACTIVE_BRIDGE != 0 {
                return true;
            }

            len = 0;
        }
    }
    len != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_configurations_name_their_network_and_type() {
        assert_eq!(
            config_network("8056c2e21c000001.conf"),
            Some(0x8056_c2e2_1c00_0001)
        );
        for other in [
            "8056c2e21c000001.local.conf",
            "8056c2e21c00001.conf",
            "x.conf",
            "lock",
        ] {
            assert_eq!(config_network(other), None, "{other}");
        }
        let private = b"v=6\nnwid=8056c2e21c000001\nts=18f2a1b3c4d\nt=0\nn=home\nC=\\0\\n\x01t=1\n";
        assert_eq!(config_private(private), Some(true));
        assert_eq!(config_private(b"ts=1\nt=0000000000000001\n"), Some(false));
        assert_eq!(config_private(b"\n"), None);
        assert_eq!(config_private(b"t=7\n"), None);
    }

    #[test]
    fn active_bridges_are_found_in_escaped_specialists() {
        let entry = |flags: u64, node: u64| ((flags << 40) | node).to_be_bytes();
        let escape = |bytes: &[u8]| -> Vec<u8> {
            bytes
                .iter()
                .flat_map(|b| match b {
                    0 => b"\\0".to_vec(),
                    b'\n' => b"\\n".to_vec(),
                    b'=' => b"\\e".to_vec(),
                    b'\\' => b"\\\\".to_vec(),
                    b'\r' => b"\\r".to_vec(),
                    other => vec![*other],
                })
                .collect()
        };
        let config = |specialists: &[[u8; 8]]| {
            let mut text = b"t=0000000000000000\nS=".to_vec();
            text.extend(escape(&specialists.concat()));
            text.extend(b"\nn=home\n");
            text
        };
        // A multicast replicator (0x08) only; its node bytes include 0x0a and 0x3d.
        assert!(!config_bridged(&config(&[entry(0x08, 0x0a_3d5c_0d00)])));
        assert!(config_bridged(&config(&[
            entry(0x08, 1),
            entry(0x02, 0x89_e92c_eee5)
        ])));
        assert!(!config_bridged(b"t=0\n"));
        assert!(config_bridged(b"S=\\q\n"));
        assert!(config_bridged(b"S=abc\n"));
    }
}
