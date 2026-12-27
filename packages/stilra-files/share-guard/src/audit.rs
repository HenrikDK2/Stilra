//! Journal records the guard reacts to. Samba writes `auth_json_audit`
//! records (auth/auth_log.c, `Authentication` version 1.x): `status`,
//! `remoteAddress` as `ipv4:ADDR:PORT` or `ipv6:ADDR:PORT` and
//! `clientAccount` as the client typed it. The connection check writes its
//! own fields through the native journal protocol.
use std::net::IpAddr;
use stilra_json::{Value, parse};
use stilra_samba_admin::{attempt::Reason, devices::Device};

pub const CHECK_IDENTIFIER: &str = "stilra-share-check";
pub const AUTHENTICATION_PREFIX: &str = "JSON Authentication: ";

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    SignIn {
        account: String,
        ip: IpAddr,
        status: String,
    },
    /// The connection check refused or admitted a share connection.
    Check {
        kind: CheckKind,
        account: String,
        ip: IpAddr,
        share: String,
        device: Option<Device>,
        reason: Option<Reason>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CheckKind {
    Opened,
    /// First sign-in: the device was pinned.
    Pinned,
    /// Not one of the person's devices.
    NewDevice,
    /// Wrong network, unknown state or a banned device.
    Refused,
}

impl CheckKind {
    pub fn text(self) -> &'static str {
        match self {
            Self::Opened => "opened",
            Self::Pinned => "pinned",
            Self::NewDevice => "new-device",
            Self::Refused => "refused",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        [Self::Opened, Self::Pinned, Self::NewDevice, Self::Refused]
            .into_iter()
            .find(|k| k.text() == text)
    }
}

impl Event {
    pub fn ip(&self) -> IpAddr {
        match self {
            Self::SignIn { ip, .. } | Self::Check { ip, .. } => *ip,
        }
    }

    /// A wrong password or other failed authentication. A device waiting
    /// for Allow or a share's own refusal is not one: the owner decides,
    /// and honest devices retry.
    pub fn failed(&self) -> bool {
        match self {
            Self::SignIn { status, .. } => status != "NT_STATUS_OK",
            Self::Check { .. } => false,
        }
    }
}

/// What a failed Samba sign-in means for the person trying. `login` is
/// whether the typed name is a real login rather than a share account.
pub fn sign_in_reason(status: &str, known: bool, login: bool) -> Option<Reason> {
    Some(match status {
        "NT_STATUS_OK" => return None,
        "NT_STATUS_WRONG_PASSWORD" if known => Reason::WrongPassword,
        "NT_STATUS_NO_SUCH_USER" | "NT_STATUS_WRONG_PASSWORD" if login => Reason::WrongUsername,
        "NT_STATUS_NO_SUCH_USER" | "NT_STATUS_WRONG_PASSWORD" => Reason::UnknownUser,
        "NT_STATUS_ACCOUNT_LOCKED_OUT" => Reason::Locked,
        "NT_STATUS_ACCOUNT_DISABLED" => Reason::AccountOff,
        _ => Reason::Refused,
    })
}

/// `ipv4:192.0.2.1:445` or `ipv6:fd00::1:445`.
pub fn remote(text: &str) -> Option<IpAddr> {
    let (family, rest) = text.split_once(':')?;
    let (address, port) = rest.rsplit_once(':')?;
    port.parse::<u16>().ok()?;
    let ip: IpAddr = address.parse().ok()?;
    match (family, ip) {
        ("ipv4", IpAddr::V4(_)) => Some(ip),
        ("ipv6", IpAddr::V6(v6)) => Some(v6.to_ipv4_mapped().map_or(ip, IpAddr::V4)),
        _ => None,
    }
}

/// Samba's audit text is `JSON Authentication: {…}` (audit_logging.c). Other
/// smbd messages may quote what a client sent, so a record must start there.
fn samba(message: &str) -> Option<Event> {
    let json = message.trim_start().strip_prefix(AUTHENTICATION_PREFIX)?;
    let record = parse(json.as_bytes()).ok()?;
    if record.get("type").as_str()? != "Authentication" {
        return None;
    }
    let body = record.get("Authentication");
    Some(Event::SignIn {
        account: body.get("clientAccount").as_str()?.to_lowercase(),
        ip: remote(body.get("remoteAddress").as_str()?)?,
        status: body.get("status").as_str()?.into(),
    })
}

fn check(entry: &Value) -> Option<Event> {
    Some(Event::Check {
        kind: CheckKind::parse(entry.get("STILRA_EVENT").as_str()?)?,
        account: entry.get("STILRA_ACCOUNT").as_str()?.into(),
        ip: entry.get("STILRA_IP").as_str()?.parse().ok()?,
        share: entry.get("STILRA_SHARE").as_str()?.into(),
        device: entry.get("STILRA_DEVICE").as_str().and_then(Device::parse),
        reason: entry.get("STILRA_REASON").as_str().and_then(Reason::parse),
    })
}

/// One `journalctl --output=json` line. Unrelated or malformed records are
/// ignored; they never widen access. Only journald's own fields are trusted:
/// any local user can log a record that claims any identifier, but not one
/// from Samba's unit, and not as root.
pub fn event(line: &[u8]) -> Option<Event> {
    let entry = parse(line).ok()?;
    if entry.get("_SYSTEMD_UNIT").as_str() != Some("samba-smbd.service") {
        return None;
    }
    if entry.get("SYSLOG_IDENTIFIER").as_str() == Some(CHECK_IDENTIFIER) {
        // Samba runs the check as root (`root preexec`).
        return (entry.get("_UID").as_str() == Some("0"))
            .then(|| check(&entry))
            .flatten();
    }
    samba(entry.get("MESSAGE").as_str()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samba_authentication_records_become_sign_in_events() {
        let message = r#"JSON Authentication: {\"timestamp\": \"2026-12-15T10:00:00\", \"type\": \"Authentication\", \"Authentication\": {\"version\": {\"major\": 1, \"minor\": 3}, \"status\": \"NT_STATUS_WRONG_PASSWORD\", \"remoteAddress\": \"ipv4:10.147.17.5:51234\", \"clientAccount\": \"Anna-K7F3\", \"passwordType\": \"NTLMv2\"}}"#;
        let line = format!(r#"{{"_SYSTEMD_UNIT":"samba-smbd.service","MESSAGE":"{message}"}}"#);
        assert_eq!(
            event(line.as_bytes()),
            Some(Event::SignIn {
                account: "anna-k7f3".into(),
                ip: "10.147.17.5".parse().unwrap(),
                status: "NT_STATUS_WRONG_PASSWORD".into(),
            })
        );
        assert!(event(line.replace("samba-smbd", "other").as_bytes()).is_none());
        // A client-chosen name that smbd quotes in another message is no record.
        let quoted = line.replace("JSON Authentication: ", "tree connect to share ");
        assert!(event(quoted.as_bytes()).is_none());
        assert!(
            event(
                line.replace(
                    "\\\"Authentication\\\", \\\"Auth",
                    "\\\"Authorization\\\", \\\"Auth"
                )
                .as_bytes()
            )
            .is_none()
        );
        assert_eq!(remote("ipv6:fd00::1:445"), Some("fd00::1".parse().unwrap()));
        assert_eq!(
            remote("ipv6:::ffff:192.0.2.1:445"),
            Some("192.0.2.1".parse().unwrap())
        );
        assert_eq!(remote("ipv4:fd00::1:445"), None);
        assert_eq!(remote("ipv4:192.0.2.1"), None);
    }

    #[test]
    fn failed_sign_ins_become_closed_reasons() {
        let reason = |status, known, login| sign_in_reason(status, known, login);
        assert_eq!(reason("NT_STATUS_OK", true, false), None);
        assert_eq!(
            reason("NT_STATUS_WRONG_PASSWORD", true, false),
            Some(Reason::WrongPassword)
        );
        assert_eq!(
            reason("NT_STATUS_NO_SUCH_USER", false, true),
            Some(Reason::WrongUsername)
        );
        assert_eq!(
            reason("NT_STATUS_NO_SUCH_USER", false, false),
            Some(Reason::UnknownUser)
        );
        assert_eq!(
            reason("NT_STATUS_ACCOUNT_LOCKED_OUT", true, false),
            Some(Reason::Locked)
        );
        assert_eq!(
            reason("NT_STATUS_ACCOUNT_DISABLED", true, false),
            Some(Reason::AccountOff)
        );
        assert_eq!(
            reason("NT_STATUS_SOMETHING", true, false),
            Some(Reason::Refused)
        );
    }

    #[test]
    fn connection_check_records_carry_the_device() {
        let line = br#"{"_SYSTEMD_UNIT":"samba-smbd.service","_UID":"0","SYSLOG_IDENTIFIER":"stilra-share-check","STILRA_EVENT":"new-device","STILRA_ACCOUNT":"anna-k7f3","STILRA_IP":"192.168.1.9","STILRA_SHARE":"photos","STILRA_DEVICE":"mac:02:00:00:00:00:09","STILRA_REASON":"device-waiting"}"#;
        let parsed = event(line).unwrap();
        assert!(!parsed.failed());
        assert_eq!(
            parsed,
            Event::Check {
                kind: CheckKind::NewDevice,
                account: "anna-k7f3".into(),
                ip: "192.168.1.9".parse().unwrap(),
                share: "photos".into(),
                device: Some(Device::Mac([2, 0, 0, 0, 0, 9])),
                reason: Some(Reason::DeviceWaiting),
            }
        );
        let text = std::str::from_utf8(line).unwrap();
        // Anyone can log this identifier with `logger` or `systemd-cat`.
        for forged in [
            text.replace(r#""_UID":"0""#, r#""_UID":"1000""#),
            text.replace(r#""_UID":"0","#, ""),
            text.replace("samba-smbd.service", "user@1000.service"),
            text.replace(r#""_SYSTEMD_UNIT":"samba-smbd.service","#, ""),
        ] {
            assert_eq!(event(forged.as_bytes()), None, "{forged}");
        }
    }
}
