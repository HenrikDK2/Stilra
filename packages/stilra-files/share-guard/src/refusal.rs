//! The firewall's own refusals. The SMB chain logs a new connection it
//! drops (rate limited, prefix below); the guard follows those kernel records
//! so one refused try reads the networks again and, if it stays refused,
//! tells the owner why instead of leaving the person with a timeout.
use std::net::IpAddr;
use stilra_json::parse;
use stilra_samba_admin::{attempt::Reason, local_api};

use super::runtime::Allowed;

/// Keep in step with the log rules in nix/modules/share-guard.nix.
pub const PREFIX: &str = "stilra-share refused: ";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Refusal {
    pub interface: String,
    pub ip: IpAddr,
}

fn interface(name: &str) -> bool {
    (1..16).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// One `journalctl --output=json` line. Only kernel records count: journald
/// sets `_TRANSPORT` itself and only root can write kernel records.
pub fn record(line: &[u8]) -> Option<Refusal> {
    let entry = parse(line).ok()?;
    if entry.get("_TRANSPORT").as_str() != Some("kernel") {
        return None;
    }
    message(entry.get("MESSAGE").as_str()?)
}

/// `stilra-share refused: IN=zt0 OUT= MAC=… SRC=10.0.0.5 DST=…`. The first
/// `SRC=` is the packet's own; quoted inner headers start with `[`.
pub fn message(text: &str) -> Option<Refusal> {
    let rest = text.strip_prefix(PREFIX)?;
    let mut name = None;
    let mut ip = None;
    for word in rest.split_ascii_whitespace() {
        if let Some(value) = word.strip_prefix("IN=") {
            name.get_or_insert(value);
        } else if let Some(value) = word.strip_prefix("SRC=") {
            ip.get_or_insert(value);
        }
    }
    let name = name.filter(|n| interface(n))?;
    let ip: IpAddr = ip?.parse().ok()?;
    let ip = match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    };
    Some(Refusal {
        interface: name.into(),
        ip,
    })
}

/// Why the source stays refused once the networks were read again; `None`
/// when a share now admits it (the person's next try opens).
pub fn reason(refusal: &Refusal, allowed: &Allowed) -> Option<Reason> {
    let mut on_interface = allowed
        .shares
        .values()
        .flatten()
        .filter(|p| p.interface == refusal.interface)
        .peekable();
    let shared = on_interface.peek().is_some();
    if on_interface.any(|p| p.prefix.contains(refusal.ip)) {
        return None;
    }
    Some(
        if local_api::tap(&refusal.interface) && !allowed.zerotier.contains_key(&refusal.interface)
        {
            Reason::ZeroTierUnread
        } else if shared {
            Reason::WrongNetwork
        } else {
            Reason::NotShared
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pairs::{Pair, Prefix};

    const LINE: &str = "stilra-share refused: IN=ztabc OUT= MAC=aa:bb:cc:dd:ee:ff:11:22:33:44:55:66:08:00 SRC=10.160.107.45 DST=10.160.107.138 LEN=52 TOS=0x00 PROTO=TCP SPT=50123 DPT=445 SYN";

    #[test]
    fn kernel_records_name_the_interface_and_the_source() {
        let refusal = message(LINE).unwrap();
        assert_eq!(refusal.interface, "ztabc");
        assert_eq!(refusal.ip.to_string(), "10.160.107.45");
        let json = format!(r#"{{"_TRANSPORT":"kernel","MESSAGE":"{LINE}"}}"#);
        assert_eq!(record(json.as_bytes()), Some(refusal));
        // A user's own record claiming the same text is not the kernel's.
        let forged = format!(r#"{{"_TRANSPORT":"journal","MESSAGE":"{LINE}"}}"#);
        assert_eq!(record(forged.as_bytes()), None);
        assert_eq!(message(&format!("x{LINE}")), None);
        assert_eq!(message("stilra-share refused: IN=a;b SRC=10.0.0.1"), None);
        assert_eq!(message("stilra-share refused: IN=eth0 SRC=nope"), None);
        let six = message("stilra-share refused: IN=eth0 OUT= SRC=fd00::5 DST=fd00::1").unwrap();
        assert_eq!(six.ip.to_string(), "fd00::5");
    }

    #[test]
    fn a_source_a_share_now_admits_needs_no_reason() {
        let pair = |interface: &str, net: &str, bits| Pair {
            interface: interface.into(),
            prefix: Prefix::new(net.parse().unwrap(), bits).unwrap(),
        };
        let refusal = message(LINE).unwrap();
        let mut allowed = Allowed::default();
        // ZeroTier answered nothing for the tap: the network was not read.
        assert_eq!(reason(&refusal, &allowed), Some(Reason::ZeroTierUnread));
        allowed
            .zerotier
            .insert("ztabc".into(), 0x8056_c2e2_1c00_0001);
        assert_eq!(reason(&refusal, &allowed), Some(Reason::NotShared));
        allowed
            .shares
            .insert("photos".into(), [pair("ztabc", "10.9.0.0", 24)].into());
        assert_eq!(reason(&refusal, &allowed), Some(Reason::WrongNetwork));
        allowed
            .shares
            .insert("music".into(), [pair("ztabc", "10.160.107.0", 24)].into());
        assert_eq!(reason(&refusal, &allowed), None);
    }
}
