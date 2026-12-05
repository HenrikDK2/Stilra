use crate::{
    Change, Pending, System,
    objects::{Objects, Properties},
    unavailable,
};

use std::io;
use stilra_dbus::{Message, Type, Value};

mod ethernet;
pub use ethernet::Ethernet;

pub(crate) const NM: &str = "org.freedesktop.NetworkManager";
pub(crate) const ROOT: &str = "/org/freedesktop/NetworkManager";
/// Access point `Flags` bit set when the point requires privacy.
const AP_FLAG_PRIVACY: u32 = 1;
const WIFI: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const WIRED: &str = "org.freedesktop.NetworkManager.Device.Wired";
const AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
pub(crate) const PROFILE: &str = "org.freedesktop.NetworkManager.Settings.Connection";

/// Network state borrowed from the system snapshot.
pub struct Network<'a> {
    pub wifi_enabled: bool,
    /// True while NetworkManager lists a wireless device.
    pub has_wifi_device: bool,
    /// None when no wired device exists.
    pub ethernet_connected: Option<bool>,
    objects: &'a Objects,
    profiles: &'a Objects,
}

pub struct AccessPoint<'a> {
    pub path: &'a str,
    pub strength: u8,
    /// True when the access point needs no key.
    pub open: bool,
    ssid: &'a [Value],
}

impl AccessPoint<'_> {
    pub fn ssid(&self) -> impl Iterator<Item = u8> + '_ {
        self.ssid.iter().filter_map(|value| match value {
            Value::Byte(byte) => Some(*byte),
            _ => None,
        })
    }
}

/// Saved VPN or WireGuard profile.
pub struct Vpn<'a> {
    pub path: &'a str,
    pub name: &'a str,
    /// Path of the active connection using this profile.
    pub active: Option<&'a str>,
}

impl<'a> Network<'a> {
    /// Read one access point; None while its properties are incomplete.
    fn ap(&self, path: &'a str) -> Option<AccessPoint<'a>> {
        let props = self.objects.get(path, AP)?;
        let Value::Array(_, ssid) = props.get("Ssid")? else {
            return None;
        };

        let Value::Byte(strength) = props.get("Strength")? else {
            return None;
        };

        Some(AccessPoint {
            path,
            ssid,
            strength: *strength,
            open: props.number("Flags")? & AP_FLAG_PRIVACY == 0
                && props.number("RsnFlags") == Some(0)
                && props.number("WpaFlags") == Some(0),
        })
    }

    pub fn active_wifi(&self) -> Option<AccessPoint<'a>> {
        self.objects
            .all(WIFI)
            .find_map(|(_, device)| self.ap(device.string("ActiveAccessPoint")?))
    }

    pub fn access_points(&self) -> impl Iterator<Item = AccessPoint<'a>> + '_ {
        self.objects
            .all(WIFI)
            .flat_map(|(_, device)| device.paths("AccessPoints"))
            .filter_map(|path| self.ap(path))
    }

    pub fn saved_profile(&self, point: &AccessPoint<'_>) -> Option<&'a str> {
        self.profiles
            .all("802-11-wireless")
            .find(|(_, profile)| matching_ssid(profile, point.ssid))
            .map(|(path, _)| path)
    }

    pub fn vpns(&self) -> impl Iterator<Item = Vpn<'a>> + '_ {
        self.profiles
            .all("connection")
            .filter(|(_, profile)| matches!(profile.string("type"), Some("vpn" | "wireguard")))
            .filter_map(|(path, profile)| {
                let active = self
                    .objects
                    .all(ACTIVE)
                    .find(|(_, active)| active.string("Connection") == Some(path))
                    .map(|(active_path, _)| active_path);

                Some(Vpn {
                    path,
                    name: profile.string("id")?,
                    active,
                })
            })
    }
}

impl System {
    pub fn network(&self) -> Option<Network<'_>> {
        let objects = self.objects(Change::Network);
        let props = objects.get(ROOT, NM)?;
        let mut wired = objects
            .all(WIRED)
            .filter_map(|(_, device)| device.flag("Carrier"));
        let ethernet_connected = wired
            .next()
            .map(|first| first || wired.any(|connected| connected));

        Some(Network {
            wifi_enabled: props.flag("WirelessEnabled")?,
            has_wifi_device: objects.all(WIFI).next().is_some(),
            ethernet_connected,
            profiles: &self.profiles,
            objects,
        })
    }

    pub fn toggle_wifi(&mut self) -> io::Result<()> {
        let enabled = !self.network().ok_or_else(unavailable)?.wifi_enabled;
        self.set_bool(Change::Network, ROOT, NM, "WirelessEnabled", enabled)
    }

    pub fn request_scan(&mut self) -> io::Result<()> {
        let (device, _) = self
            .objects(Change::Network)
            .all(WIFI)
            .next()
            .ok_or_else(unavailable)?;
        let msg = Message::call(
            self.owner(Change::Network)?,
            device,
            WIFI,
            "RequestScan",
            vec![Value::dict_sv([])],
        );

        self.send(Change::Network, msg, Pending::Command)
    }

    pub fn connect(&mut self, access_point: &str) -> io::Result<()> {
        let network = self.network().ok_or_else(unavailable)?;
        let point = network.ap(access_point).ok_or_else(unavailable)?;
        let (device, _) = network
            .objects
            .all(WIFI)
            .find(|(_, device)| {
                device
                    .paths("AccessPoints")
                    .any(|path| path == access_point)
            })
            .ok_or_else(unavailable)?;
        let (member, first) = if let Some(profile) = network.saved_profile(&point) {
            ("ActivateConnection", Value::Path(profile.into()))
        } else if point.open {
            let settings = Type::parse("a{sa{sv}}")?.remove(0);
            let Type::Array(entry) = settings else {
                unreachable!()
            };

            ("AddAndActivateConnection", Value::Array(*entry, vec![]))
        } else {
            return Err(io::Error::other(
                "secured access point needs a saved profile",
            ));
        };
        let msg = Message::call(
            self.owner(Change::Network)?,
            ROOT,
            NM,
            member,
            vec![
                first,
                Value::Path(device.into()),
                Value::Path(access_point.into()),
            ],
        );

        self.send(Change::Network, msg, Pending::Command)
    }

    pub fn toggle_vpn(&mut self, path: &str) -> io::Result<()> {
        let network = self.network().ok_or_else(unavailable)?;
        let vpn = network
            .vpns()
            .find(|vpn| vpn.path == path)
            .ok_or_else(unavailable)?;
        let (member, body) = if let Some(active) = vpn.active {
            ("DeactivateConnection", vec![Value::Path(active.into())])
        } else {
            (
                "ActivateConnection",
                vec![
                    Value::Path(path.into()),
                    Value::Path("/".into()),
                    Value::Path("/".into()),
                ],
            )
        };
        let msg = Message::call(self.owner(Change::Network)?, ROOT, NM, member, body);

        self.send(Change::Network, msg, Pending::Command)
    }
}

fn matching_ssid(props: &Properties, ssid: &[Value]) -> bool {
    matches!(props.get("ssid"), Some(Value::Array(_, bytes)) if bytes == ssid)
}
