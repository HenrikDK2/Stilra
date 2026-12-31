//! Notices from the root guard to the owner's session. The guard writes one
//! file per notice into a directory only the owner can read; a user path
//! unit starts the notifier, which shows them and removes the files.
use stilra_json::{Dict, Style, Value, dumps, parse};
use stilra_samba_admin_api::devices::Device;

pub const DIRECTORY: &str = "/run/stilra-share-guard/notify";
/// Unread notices kept per owner; more are dropped until some are read.
pub const MAX_WAITING: usize = 32;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    /// Allow and Block for a new device: the account and the device.
    pub device: Option<(String, Device)>,
}

impl Notice {
    pub fn lockout(person: &str, folder: &str) -> Self {
        Self::plain(
            format!("Sign-in paused for {person}"),
            format!("Too many wrong passwords for {folder}."),
        )
    }

    pub fn banned(person: &str, folder: &str) -> Self {
        Self::plain(
            format!("{person} is blocked"),
            format!("Locked out twice in 24 hours. Unblock in {folder} sharing."),
        )
    }

    pub fn device_blocked(address: &str, folder: &str) -> Self {
        Self::plain(
            "Device blocked".into(),
            format!("Too many failed sign-ins from {address} on {folder}."),
        )
    }

    /// A trusted network's fingerprint or router key no longer matches.
    pub fn network_changed(network: &str) -> Self {
        Self::plain(
            "This network looks different".into(),
            format!("Shares stay closed on {network}. If it is yours, trust it again in sharing."),
        )
    }

    /// A just-trusted network's router could not be asked for its key.
    pub fn network_unproven(network: &str) -> Self {
        Self::plain(
            "This network could not be checked".into(),
            format!(
                "Shares stay closed on {network}. Its router did not answer; trust it again in sharing to retry."
            ),
        )
    }

    pub fn new_device(
        person: &str,
        account: &str,
        device: Device,
        name: &str,
        address: &str,
    ) -> Self {
        Self {
            title: format!("{person} is trying to sign in from a new device"),
            body: format!("{name} · {address}"),
            device: Some((account.into(), device)),
        }
    }

    fn plain(title: String, body: String) -> Self {
        Self {
            title,
            body,
            device: None,
        }
    }

    pub fn encode(&self) -> String {
        let mut row = Dict::new();
        row.insert("title", Value::Str(self.title.clone()));
        row.insert("body", Value::Str(self.body.clone()));
        if let Some((account, device)) = &self.device {
            row.insert("account", Value::Str(account.clone()));
            row.insert("device", Value::Str(device.to_string()));
        }
        dumps(&Value::Dict(row), Style::Compact)
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let row = parse(bytes).ok()?;
        let device = match (row.get("account").as_str(), row.get("device").as_str()) {
            (Some(account), Some(device)) => Some((account.into(), Device::parse(device)?)),
            (None, None) => None,
            _ => return None,
        };
        Some(Self {
            title: row.get("title").as_str()?.into(),
            body: row.get("body").as_str()?.into(),
            device,
        })
    }
}

/// How a device is named in a notice: the name a LAN device announces,
/// else its hardware address.
pub fn device_name(device: Device, announced: Option<&str>) -> String {
    if let (Device::Mac(_), Some(name)) = (device, announced) {
        return name.into();
    }
    match device {
        Device::ZeroTier(node) => format!("ZeroTier device {node:010x}"),
        Device::Mac(mac) => format!(
            "Device {}",
            stilra_samba_admin_api::network::format_mac(&mac)
        ),
        Device::Ip(ip) => ip.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approved_texts_and_round_trip() {
        let lockout = Notice::lockout("Anna", "Photos");
        assert_eq!(lockout.title, "Sign-in paused for Anna");
        assert_eq!(lockout.body, "Too many wrong passwords for Photos.");
        let banned = Notice::banned("Anna", "Photos");
        assert_eq!(banned.title, "Anna is blocked");
        assert_eq!(
            banned.body,
            "Locked out twice in 24 hours. Unblock in Photos sharing."
        );
        let blocked = Notice::device_blocked("192.168.1.9", "Photos");
        assert_eq!(blocked.title, "Device blocked");
        assert_eq!(
            blocked.body,
            "Too many failed sign-ins from 192.168.1.9 on Photos."
        );
        let changed = Notice::network_changed("Home");
        assert_eq!(changed.title, "This network looks different");
        assert_eq!(
            changed.body,
            "Shares stay closed on Home. If it is yours, trust it again in sharing."
        );
        let device = Device::ZeroTier(0x89_e92c_eee5);
        let new = Notice::new_device(
            "Anna",
            "anna-k7f3",
            device,
            &device_name(device, Some("ignored")),
            "10.147.17.5",
        );
        assert_eq!(new.title, "Anna is trying to sign in from a new device");
        assert_eq!(new.body, "ZeroTier device 89e92ceee5 · 10.147.17.5");
        let mac = Device::Mac([2, 0, 0, 0, 0, 1]);
        assert_eq!(device_name(mac, Some("ANNS-PC")), "ANNS-PC");
        assert_eq!(device_name(mac, None), "Device 02:00:00:00:00:01");
        for notice in [lockout, new] {
            assert_eq!(Notice::decode(notice.encode().as_bytes()), Some(notice));
        }
    }
}
