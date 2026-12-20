use super::{ACTIVE, AP, AP_FLAG_PRIVACY, NM, Network, ROOT, WIFI};
use stilra_dbus::{
    Value,
    object_manager::{Objects, Properties},
};

stilra_dbus::proxy_properties! {
    struct AccessPointFields<'a> {
        ssid: &'a [Value] = "Ssid" => Array,
        strength: u8 = "Strength" => Byte,
        flags: u32 = "Flags" => U32,
        rsn: u32 = "RsnFlags" => U32,
        wpa: u32 = "WpaFlags" => U32,
    }
}

/// Network state borrowed from the system snapshot.
///
/// ```
/// fn active(snapshot: &stilra_network::Snapshot<'_>) -> bool {
///     snapshot.wifi_enabled
/// }
/// ```
pub struct Snapshot<'a> {
    pub wifi_enabled: bool,
    /// True while NetworkManager lists a wireless device.
    pub has_wifi_device: bool,
    /// None when no wired device exists.
    pub ethernet_connected: Option<bool>,
    pub(super) objects: &'a Objects,
    profiles: &'a Objects,
}

/// `NM_802_11_AP_SEC_KEY_MGMT_SAE`: WPA3-Personal (Simultaneous Authentication of Equals).
const AP_SEC_KEY_MGMT_SAE: u32 = 0x0000_0400;

/// A discovered wireless network.
///
/// ```
/// fn active(snapshot: &stilra_network::AccessPoint<'_>) -> bool {
///     snapshot.open
/// }
/// ```
pub struct AccessPoint<'a> {
    pub path: &'a str,
    pub strength: u8,
    /// True when the access point needs no key.
    pub open: bool,
    pub(super) key_mgmt: &'static str,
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
///
/// ```
/// fn active(snapshot: &stilra_network::Vpn<'_>) -> bool {
///     snapshot.active.is_some()
/// }
/// ```
pub struct Vpn<'a> {
    pub path: &'a str,
    pub name: &'a str,
    /// Stable profile identity; survives renames and restarts.
    pub uuid: Option<&'a str>,
    /// Path of the active connection using this profile.
    pub active: Option<&'a str>,
    pub state: VpnState,
}

/// Connection phase of a VPN profile, from its active connection's `State`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VpnState {
    Off,
    /// `NM_ACTIVE_CONNECTION_STATE_ACTIVATING`.
    Connecting,
    On,
}

impl VpnState {
    /// An active connection without a `State` property counts as up.
    pub fn from_active(state: Option<u32>) -> Self {
        match state {
            Some(1) => Self::Connecting,
            Some(3 | 4) => Self::Off,
            _ => Self::On,
        }
    }
}

impl<'a> Snapshot<'a> {
    /// Read one access point; None while its properties are incomplete.
    pub(super) fn ap(&self, path: &'a str) -> Option<AccessPoint<'a>> {
        access_point(self.objects, path)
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

    pub(super) fn device_for(&self, point: &AccessPoint<'_>) -> Option<&'a str> {
        self.objects
            .all(WIFI)
            .find(|(_, props)| props.paths("AccessPoints").any(|path| path == point.path))
            .map(|(path, _)| path)
    }

    pub fn saved_profile(&self, point: &AccessPoint<'_>) -> Option<&'a str> {
        self.profile_on(self.device_for(point)?, point)
    }

    pub(super) fn profile_on(&self, device: &str, point: &AccessPoint<'_>) -> Option<&'a str> {
        self.objects
            .get(device, super::DEVICE)?
            .paths("AvailableConnections")
            .find(|path| {
                self.profiles
                    .get(path, "802-11-wireless")
                    .is_some_and(|profile| matching_ssid(profile, point.ssid))
            })
    }

    /// True once NetworkManager reports global connectivity (`NM_STATE_CONNECTED_GLOBAL`).
    pub fn online(&self) -> bool {
        self.objects
            .get(ROOT, NM)
            .and_then(|props| props.get("State"))
            .is_some_and(|state| matches!(state, Value::U32(70..)))
    }

    pub fn vpns(&self) -> impl Iterator<Item = Vpn<'a>> + '_ {
        self.profiles
            .all("connection")
            .filter(|(_, profile)| matches!(profile.string("type"), Some("vpn" | "wireguard")))
            .filter_map(|(path, profile)| {
                let found = self
                    .objects
                    .all(ACTIVE)
                    .find(|(_, active)| active.string("Connection") == Some(path));
                let state = found.map_or(VpnState::Off, |(_, active)| {
                    VpnState::from_active(active.number("State"))
                });

                Some(Vpn {
                    path,
                    name: profile.string("id")?,
                    uuid: profile.string("uuid"),
                    active: found.map(|(active_path, _)| active_path),
                    state,
                })
            })
    }
}

impl Network {
    pub fn current(&self) -> Option<Snapshot<'_>> {
        let objects = self.mirror.objects();
        let props = objects.get(ROOT, NM)?;
        let mut network = Snapshot {
            wifi_enabled: props.flag("WirelessEnabled")?,
            has_wifi_device: objects.all(WIFI).next().is_some(),
            ethernet_connected: None,
            profiles: &self.profiles,
            objects,
        };

        network.ethernet_connected = network
            .wired_device()
            .map(|(path, _)| network.wired_active(path).is_some());

        Some(network)
    }
}

/// Read one access point of the mirrored objects; None while its properties are incomplete.
pub(super) fn access_point<'a>(objects: &'a Objects, path: &'a str) -> Option<AccessPoint<'a>> {
    let props = objects.get(path, AP)?;
    let fields = AccessPointFields::read_fields(|key| props.get(key));
    let rsn = fields.rsn?;
    let wpa = fields.wpa?;

    Some(AccessPoint {
        path,
        ssid: fields.ssid?,
        strength: fields.strength?,
        open: fields.flags? & AP_FLAG_PRIVACY == 0 && rsn == 0 && wpa == 0,
        key_mgmt: if rsn & AP_SEC_KEY_MGMT_SAE != 0 {
            "sae"
        } else {
            "wpa-psk"
        },
    })
}

fn matching_ssid(props: &Properties, ssid: &[Value]) -> bool {
    matches!(props.get("ssid"), Some(Value::Array(_, bytes)) if bytes == ssid)
}

#[test]
fn saved_wifi_must_be_available_on_the_points_device() {
    use stilra_dbus::Type;
    let mut objects = Objects::default();
    let mut profiles = Objects::default();
    let paths = |path: &str| Value::Array(Type::Basic('o'), vec![Value::Path(path.into())]);
    let ssid = [Value::Byte(42)];
    for path in ["/other", "/match"] {
        profiles.replace(
            path.into(),
            "802-11-wireless".into(),
            Value::dict_sv([("ssid".into(), Value::Array(Type::Basic('y'), ssid.to_vec()))]),
        );
    }
    objects.replace(
        "/wifi".into(),
        WIFI.into(),
        Value::dict_sv([("AccessPoints".into(), paths("/ap"))]),
    );
    objects.replace(
        "/second".into(),
        crate::DEVICE.into(),
        Value::dict_sv([("AvailableConnections".into(), paths("/other"))]),
    );
    let point = AccessPoint {
        path: "/ap",
        ssid: &ssid,
        strength: 0,
        open: false,
        key_mgmt: "wpa-psk",
    };
    for (available, expected) in [("/missing", None), ("/match", Some("/match"))] {
        objects.replace(
            "/wifi".into(),
            crate::DEVICE.into(),
            Value::dict_sv([("AvailableConnections".into(), paths(available))]),
        );
        let snapshot = Snapshot {
            objects: &objects,
            profiles: &profiles,
            wifi_enabled: true,
            has_wifi_device: true,
            ethernet_connected: None,
        };
        assert_eq!(snapshot.saved_profile(&point), expected);
    }
}
