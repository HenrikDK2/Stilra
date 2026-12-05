//! NetworkManager fixture: Wi-Fi access points, one VPN profile, one wired device.
use crate::wire::*;
use crate::{Service, log};
use stilra_dbus::{Connection, Kind, Message, Type, Value};

const NM: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const WIFI: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const WIRED: &str = "org.freedesktop.NetworkManager.Device.Wired";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
const PROFILE: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const VPN_PROFILE: &str = "/vpn";
const SAVED_PROFILE: &str = "/saved";
const VPN_ACTIVE: &str = "/active/vpn";
const WIFI_ACTIVE: &str = "/active/wifi";
const ETHERNET_ACTIVE: &str = "/active/ethernet";
/// `Flags` bit and security flags a secured access point reports.
const PRIVACY: u32 = 1;
const PSK_FLAGS: u32 = 0x108;

struct Point {
    path: String,
    ssid: &'static str,
    strength: u8,
    secured: bool,
}

pub struct Network {
    enabled: bool,
    points: Vec<Point>,
    active: Option<String>,
    vpn_active: bool,
    scanned: bool,
    ethernet_active: Option<&'static str>,
}

fn point(index: usize, ssid: &'static str, strength: u8, secured: bool) -> Point {
    Point {
        path: format!("/ap/{index}"),
        ssid,
        strength,
        secured,
    }
}

fn paths(items: &[&str]) -> Value {
    Value::Array(
        Type::Basic('o'),
        items.iter().map(|item| path(item)).collect(),
    )
}

fn ssid_bytes(ssid: &str) -> Value {
    Value::Array(Type::Basic('y'), ssid.bytes().map(Value::Byte).collect())
}

/// The `psk` a new-connection settings dictionary carries.
fn find_psk(value: &Value) -> Option<String> {
    match value {
        Value::Array(_, items) => items.iter().find_map(find_psk),
        Value::Variant(inner) => find_psk(inner),
        Value::Entry(key, inner) if **key == string("psk") => match &**inner {
            Value::Variant(text) => match &**text {
                Value::String(text) => Some(text.clone()),
                _ => None,
            },
            _ => None,
        },
        Value::Entry(_, inner) => find_psk(inner),
        _ => None,
    }
}

impl Network {
    pub fn new() -> Self {
        Self {
            enabled: true,
            points: vec![
                point(1, "Home", 88, true),
                point(2, "Guest", 64, false),
                point(3, "Neighbor", 41, true),
            ],
            active: Some("/ap/1".into()),
            vpn_active: false,
            scanned: false,
            ethernet_active: Some(ETHERNET_ACTIVE),
        }
    }

    fn visible(&self) -> Vec<&str> {
        if !self.enabled {
            return vec![];
        }

        self.points.iter().map(|p| p.path.as_str()).collect()
    }

    fn wifi_properties(&self) -> Vec<(&str, Value)> {
        let active = self.active.as_deref().filter(|_| self.enabled);

        vec![
            ("ActiveAccessPoint", path(active.unwrap_or("/"))),
            ("AccessPoints", paths(&self.visible())),
        ]
    }

    fn point_object(point: &Point) -> (Value, Value) {
        let security = if point.secured { PSK_FLAGS } else { 0 };

        object(
            &point.path,
            AP,
            vec![
                ("Ssid", ssid_bytes(point.ssid)),
                ("Strength", Value::Byte(point.strength)),
                ("Flags", Value::U32(if point.secured { PRIVACY } else { 0 })),
                ("WpaFlags", Value::U32(0)),
                ("RsnFlags", Value::U32(security)),
            ],
        )
    }

    fn objects(&self) -> Value {
        let mut items = vec![
            object(
                ROOT,
                NM,
                vec![("WirelessEnabled", Value::Bool(self.enabled))],
            ),
            object("/wifi", WIFI, self.wifi_properties()),
            object(SAVED_PROFILE, PROFILE, vec![]),
            object(VPN_PROFILE, PROFILE, vec![]),
            object(
                "/eth",
                WIRED,
                vec![
                    ("Carrier", Value::Bool(true)),
                    ("Speed", Value::U32(2500)),
                    ("HwAddress", string("52:54:00:12:34:56")),
                ],
            ),
            object("/eth", DEVICE, self.ethernet_properties()),
            object(
                "/ip4",
                "org.freedesktop.NetworkManager.IP4Config",
                vec![
                    ("AddressData", address_list(&[("192.168.1.20", Some(24))])),
                    ("Gateway", string("192.168.1.1")),
                    ("NameserverData", address_list(&[("1.1.1.1", None)])),
                ],
            ),
        ];

        items.extend(self.points.iter().map(Self::point_object));

        if self.vpn_active {
            items.push(Self::vpn_active_object());
        }

        dictionary("a{oa{sa{sv}}}", items)
    }

    fn vpn_active_object() -> (Value, Value) {
        object(VPN_ACTIVE, ACTIVE, vec![("Connection", path(VPN_PROFILE))])
    }

    fn ethernet_properties(&self) -> Vec<(&str, Value)> {
        let ip_config = self.ethernet_active.map_or("/", |_| "/ip4");

        vec![
            ("Interface", string("enp3s0")),
            ("Ip4Config", path(ip_config)),
            (
                "ActiveConnection",
                path(self.ethernet_active.unwrap_or("/")),
            ),
        ]
    }

    fn set_ethernet(&mut self, bus: &mut Connection, active: bool) {
        self.ethernet_active = active.then_some(ETHERNET_ACTIVE);
        log(
            "nm",
            if active {
                "ethernet up"
            } else {
                "ethernet down"
            },
        );
        bus.send(changed("/eth", DEVICE, self.ethernet_properties()))
            .unwrap();
    }

    fn settings(&self, profile: &str) -> Value {
        let (section, fields) = if profile == SAVED_PROFILE {
            ("802-11-wireless", vec![("ssid", ssid_bytes("Home"))])
        } else {
            (
                "connection",
                vec![("type", string("vpn")), ("id", string("office"))],
            )
        };

        dictionary("a{sa{sv}}", vec![(string(section), props(fields))])
    }

    fn set_wifi(&mut self, bus: &mut Connection, enabled: bool) {
        self.enabled = enabled;
        log(
            "nm",
            format_args!("wifi {}", if enabled { "on" } else { "off" }),
        );
        bus.send(changed(
            ROOT,
            NM,
            vec![("WirelessEnabled", Value::Bool(enabled))],
        ))
        .unwrap();
        bus.send(changed("/wifi", WIFI, self.wifi_properties()))
            .unwrap();
    }

    /// The first scan reveals one more access point.
    fn scan(&mut self, bus: &mut Connection) {
        log("nm", "scan");

        if self.scanned || !self.enabled {
            return;
        }

        self.scanned = true;
        // Weakest of all: it lists last, so rows already shown keep their places.
        self.points.push(point(4, "Fresh", 30, true));
        bus.send(added(Self::point_object(self.points.last().unwrap())))
            .unwrap();
        bus.send(changed("/wifi", WIFI, self.wifi_properties()))
            .unwrap();
    }

    fn connect(&mut self, bus: &mut Connection, access_point: &str, how: &str) {
        let ssid = self
            .points
            .iter()
            .find(|p| p.path == access_point)
            .map_or("?", |p| p.ssid);

        log("nm", format_args!("connect {ssid} {how}"));
        self.active = Some(access_point.into());
        bus.send(changed("/wifi", WIFI, self.wifi_properties()))
            .unwrap();
    }

    fn call(&mut self, bus: &mut Connection, msg: &Message) -> Result<Vec<Value>, String> {
        let target = |index: usize| match msg.body.get(index) {
            Some(Value::Path(text)) => text.clone(),
            _ => String::new(),
        };

        Ok(match msg.member.as_deref().unwrap_or("") {
            "GetManagedObjects" => vec![self.objects()],
            "GetSettings" => vec![self.settings(msg.path.as_deref().unwrap_or(""))],
            "Set" => {
                let Some(Value::Variant(value)) = msg.body.get(2) else {
                    return Err("Set needs a value".into());
                };

                self.set_wifi(bus, **value == Value::Bool(true));
                vec![]
            }
            "RequestScan" => {
                self.scan(bus);
                vec![]
            }
            "ActivateConnection" if target(0) == VPN_PROFILE => {
                log("nm", "vpn up");
                self.vpn_active = true;
                bus.send(added(Self::vpn_active_object())).unwrap();
                vec![path(VPN_ACTIVE)]
            }
            "ActivateConnection" if target(1) == "/eth" && target(0) == "/" && target(2) == "/" => {
                self.set_ethernet(bus, true);
                vec![path(ETHERNET_ACTIVE)]
            }
            "ActivateConnection" => {
                self.connect(bus, &target(2), "saved");
                vec![path(WIFI_ACTIVE)]
            }
            "AddAndActivateConnection" => {
                let how = match find_psk(&msg.body[0]) {
                    Some(psk) => format!("psk={psk}"),
                    None => "open".into(),
                };

                self.connect(bus, &target(2), &how);
                vec![path("/profile"), path(WIFI_ACTIVE)]
            }
            "DeactivateConnection" if target(0) == ETHERNET_ACTIVE => {
                self.set_ethernet(bus, false);
                vec![]
            }
            "DeactivateConnection" if target(0) == VPN_ACTIVE => {
                log("nm", "vpn down");
                self.vpn_active = false;
                bus.send(removed(VPN_ACTIVE, &[ACTIVE])).unwrap();
                vec![]
            }
            other => return Err(format!("unexpected {other}")),
        })
    }
}

impl Service for Network {
    fn label(&self) -> &'static str {
        "nm"
    }

    fn bus_name(&self) -> Option<&'static str> {
        Some(NM)
    }

    fn system(&self) -> bool {
        true
    }

    fn handle(&mut self, bus: &mut Connection, msg: &Message) {
        if msg.kind != Kind::Call {
            return;
        }

        let reply = match self.call(bus, msg) {
            Ok(body) => msg.reply(body),
            Err(text) => {
                log("nm", &text);
                msg.error("org.freedesktop.DBus.Error.NotSupported", &text)
            }
        };

        bus.send(reply).unwrap();
    }
}
