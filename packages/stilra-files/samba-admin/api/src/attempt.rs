//! Why the latest connection to a share did not open it. The connection
//! check and the guard record one closed reason per share and owner; the
//! owner's view shows it, so one try explains itself. Only the share name
//! and the peer's address are kept: never passwords, accounts or paths.
use std::net::IpAddr;
use stilra_json::{Dict, Style, Value, dumps, parse};

pub const ATTEMPTS: &str = "/var/lib/stilra-samba/pins/attempts.json";
pub const MAX: usize = 64;

macro_rules! reasons {
    ($($name:ident $code:literal $text:literal,)+) => {
        /// A closed list. The code is the journal's `STILRA_REASON`.
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum Reason { $($name),+ }

        impl Reason {
            pub const ALL: &[Self] = &[$(Self::$name),+];

            pub fn code(self) -> &'static str {
                match self { $(Self::$name => $code),+ }
            }

            /// For "Last attempt from …: <text>".
            pub fn text(self) -> &'static str {
                match self { $(Self::$name => $text),+ }
            }
        }
    };
}

reasons! {
    State "state-unreadable" "sharing state couldn’t be read",
    Share "unknown-share" "no such share",
    Address "bad-address" "unusable address",
    Neighbour "no-device-entry" "device not found on the network",
    DeviceId "no-device-id" "device couldn’t be identified",
    Folder "folder-changed" "the shared folder changed",
    UnknownUser "unknown-user" "unknown user",
    WrongUsername "wrong-username" "wrong user name",
    WrongPassword "wrong-password" "wrong password",
    AccountOff "account-off" "the account is off",
    NotMember "not-on-share" "not invited to this share",
    WrongNetwork "wrong-network" "wrong network",
    NotShared "network-not-shared" "no share is on that network",
    ZeroTierUnread "zerotier-unread" "ZeroTier network not ready here",
    Banned "banned" "blocked",
    Locked "locked" "locked after too many tries",
    DeviceWaiting "device-waiting" "device waiting for Allow",
    ProtocolMismatch "protocol-mismatch" "needs SMB 3",
    EncryptionRequired "encryption-required" "needs encryption",
    Refused "refused-by-check" "refused",
}

impl Reason {
    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|r| r.code() == code)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Attempt {
    pub owner: u32,
    /// Lowercase share name; empty when only the sign-in is known.
    pub share: String,
    pub peer: IpAddr,
    pub at: u64,
    pub reason: Reason,
}

/// The newest attempt per owner and share replaces the older one.
pub fn record(list: &mut Vec<Attempt>, attempt: Attempt) {
    list.retain(|a| (a.owner, &a.share) != (attempt.owner, &attempt.share));
    list.push(attempt);
    if list.len() > MAX {
        list.remove(0);
    }
}

pub fn to_value(list: &[Attempt]) -> Value {
    Value::List(
        list.iter()
            .map(|a| {
                let mut dict = Dict::new();
                dict.insert("owner", Value::Int(i64::from(a.owner)));
                dict.insert("share", Value::Str(a.share.clone()));
                dict.insert("peer", Value::Str(a.peer.to_string()));
                dict.insert("at", Value::Int(a.at as i64));
                dict.insert("reason", Value::Str(a.reason.code().into()));
                Value::Dict(dict)
            })
            .collect(),
    )
}

pub fn from_value(value: &Value) -> Option<Vec<Attempt>> {
    let Value::List(rows) = value else {
        return matches!(value, Value::Null).then(Vec::new);
    };
    rows.iter()
        .map(|row| {
            Some(Attempt {
                owner: u32::try_from(row.get("owner").as_i64()?).ok()?,
                share: row.get("share").as_str()?.to_owned(),
                peer: row.get("peer").as_str()?.parse().ok()?,
                at: u64::try_from(row.get("at").as_i64()?).ok()?,
                reason: Reason::parse(row.get("reason").as_str()?)?,
            })
        })
        .collect()
}

pub fn encode(list: &[Attempt]) -> String {
    dumps(&to_value(list), Style::Indent) + "\n"
}

pub fn decode(bytes: &[u8]) -> Option<Vec<Attempt>> {
    from_value(&parse(bytes).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_unique_and_round_trip() {
        for reason in Reason::ALL {
            assert_eq!(Reason::parse(reason.code()), Some(*reason));
            assert!(!reason.text().is_empty());
        }
        let mut codes: Vec<_> = Reason::ALL.iter().map(|r| r.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), Reason::ALL.len());
    }

    #[test]
    fn the_newest_attempt_per_share_replaces_the_older_and_files_round_trip() {
        let at = |owner, share: &str, n, reason| Attempt {
            owner,
            share: share.into(),
            peer: "192.0.2.7".parse().unwrap(),
            at: n,
            reason,
        };
        let mut list = Vec::new();
        record(&mut list, at(1, "photos", 1, Reason::WrongPassword));
        record(&mut list, at(2, "photos", 2, Reason::Banned));
        record(&mut list, at(1, "photos", 3, Reason::DeviceWaiting));
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].reason, Reason::DeviceWaiting);
        assert_eq!(decode(encode(&list).as_bytes()), Some(list));
        assert!(
            decode(br#"[{"owner":1,"share":"a","peer":"x","at":1,"reason":"banned"}]"#).is_none()
        );
        assert!(
            decode(br#"[{"owner":1,"share":"a","peer":"::1","at":1,"reason":"other"}]"#).is_none()
        );
        assert!(decode(b"").is_none());
    }
}
