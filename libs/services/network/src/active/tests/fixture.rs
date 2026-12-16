//! NetworkManager objects as the daemon exports them, down to the property names.

use crate::{ACTIVE, AP, DEVICE, DHCP4, IP4, IP6, NM, ROOT, WIFI};
use stilra_dbus::{Type, Value, object_manager::Objects, testing::FixtureObjects};

pub(super) const UUID_WIFI: &str = "11111111-2222-4333-8444-555555555555";
pub(super) const UUID_WIRED: &str = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";

pub(super) fn string(text: &str) -> Value {
    Value::String(text.into())
}

pub(super) fn path(text: &str) -> Value {
    Value::Path(text.into())
}

fn paths(items: &[&str]) -> Value {
    Value::Array(
        Type::Basic('o'),
        items.iter().map(|item| path(item)).collect(),
    )
}

fn dicts(items: Vec<Vec<(&str, Value)>>) -> Value {
    let element = Type::parse("a{sv}").unwrap().remove(0);
    let items = items
        .into_iter()
        .map(|item| Value::dict_sv(item.into_iter().map(|(key, value)| (key.into(), value))));

    Value::Array(element, items.collect())
}

/// An `AddressData` or `RouteData` item.
fn item(fields: &[(&'static str, &str)], prefix: u32) -> Vec<(&'static str, Value)> {
    let mut item: Vec<_> = fields
        .iter()
        .map(|(key, value)| (*key, string(value)))
        .collect();
    item.push(("prefix", Value::U32(prefix)));
    item
}

/// One IP configuration: addresses, routes and a gateway ("" for none).
pub(super) struct Config {
    pub addresses: Vec<(&'static str, u32)>,
    /// `(dest, prefix, next hop)`; an empty next hop is an on-link route.
    pub routes: Vec<(&'static str, u32, &'static str)>,
    pub gateway: &'static str,
}

pub(super) struct Connection {
    pub number: u32,
    pub uuid: &'static str,
    pub type_name: &'static str,
    pub interface: &'static str,
    pub state: u32,
    pub vpn: bool,
    pub default: bool,
    pub ip4: Option<Config>,
    pub ip6: Option<Config>,
    /// DHCPv4 server identifier.
    pub dhcp_server: Option<&'static str>,
    /// LLDP chassis and port of the neighbour.
    pub lldp: Option<(&'static str, &'static str)>,
}

impl Connection {
    pub(super) fn new(
        number: u32,
        uuid: &'static str,
        type_name: &'static str,
        interface: &'static str,
    ) -> Self {
        Self {
            number,
            uuid,
            type_name,
            interface,
            state: 2,
            vpn: false,
            default: false,
            ip4: None,
            ip6: None,
            dhcp_server: None,
            lldp: None,
        }
    }
}

pub(super) struct Fixture {
    pub objects: FixtureObjects,
    entries: Vec<(String, String)>,
}

impl Fixture {
    pub(super) fn new() -> Self {
        let mut fixture = Self {
            objects: FixtureObjects::new("/org/freedesktop"),
            entries: Vec::new(),
        };
        fixture.put(
            ROOT,
            NM,
            [
                ("State", Value::U32(70)),
                ("WirelessEnabled", Value::Bool(true)),
            ],
        );

        fixture
    }

    pub(super) fn put<'a>(
        &mut self,
        path: &str,
        interface: &str,
        props: impl IntoIterator<Item = (&'a str, Value)>,
    ) {
        self.objects.insert(path, interface, props);
        self.entries.push((path.into(), interface.into()));
    }

    /// The mirror's view of the fixture.
    pub(super) fn mirrored(&self) -> Objects {
        let mut objects = Objects::default();

        for (path, interface) in &self.entries {
            let values = self.objects.properties(path, interface).unwrap();
            objects.replace(path.clone(), interface.clone(), values);
        }

        objects
    }

    /// Add `/Devices/N`, the active connection, and its IP configurations.
    pub(super) fn connection(&mut self, spec: Connection) {
        let n = spec.number;
        let device = format!("{ROOT}/Devices/{n}");
        let active = format!("{ROOT}/ActiveConnection/{n}");
        let configs = [
            ("Ip4Config", "IP4Config", IP4, spec.ip4),
            ("Ip6Config", "IP6Config", IP6, spec.ip6),
        ];
        let mut links = Vec::new();

        for (key, kind, interface, config) in configs {
            let target = match config {
                Some(config) => {
                    let object = format!("{ROOT}/{kind}/{n}");
                    self.put(&object, interface, config.properties());
                    object
                }
                None => "/".into(),
            };
            links.push((key, path(&target)));
        }

        let dhcp = match spec.dhcp_server {
            Some(server) => {
                let object = format!("{ROOT}/DHCP4Config/{n}");
                let options = [("dhcp_server_identifier".into(), string(server))];
                self.put(&object, DHCP4, [("Options", Value::dict_sv(options))]);
                object
            }
            None => "/".into(),
        };
        links.push(("Dhcp4Config", path(&dhcp)));
        let lldp = spec.lldp.map(|(chassis, port)| {
            vec![("chassis-id", string(chassis)), ("port-id", string(port))]
        });

        self.put(
            &device,
            DEVICE,
            [
                ("Interface", string(spec.interface)),
                ("IpInterface", string(spec.interface)),
                ("LldpNeighbors", dicts(lldp.into_iter().collect())),
            ],
        );

        let mut props = vec![
            ("Uuid", string(spec.uuid)),
            ("Id", string("Home")),
            ("Type", string(spec.type_name)),
            ("State", Value::U32(spec.state)),
            ("Vpn", Value::Bool(spec.vpn)),
            ("Default", Value::Bool(spec.default)),
            ("Default6", Value::Bool(false)),
            ("Devices", paths(&[&device])),
            ("SpecificObject", path("/")),
        ];
        props.extend(links);
        self.put(&active, ACTIVE, props);
    }

    /// Join the Wi-Fi device of connection `n` to a new access point.
    pub(super) fn join(&mut self, n: u32, ssid: &[u8], secured: bool) {
        let point = format!("{ROOT}/AccessPoint/{n}");
        let device = format!("{ROOT}/Devices/{n}");
        let ssid = Value::Array(
            Type::Basic('y'),
            ssid.iter().map(|byte| Value::Byte(*byte)).collect(),
        );

        self.put(
            &point,
            AP,
            [
                ("Ssid", ssid),
                ("Strength", Value::Byte(70)),
                ("Flags", Value::U32(u32::from(secured))),
                ("WpaFlags", Value::U32(0)),
                ("RsnFlags", Value::U32(if secured { 0x188 } else { 0 })),
            ],
        );
        self.put(&device, WIFI, [("ActiveAccessPoint", path(&point))]);
    }
}

impl Config {
    fn properties(&self) -> Vec<(&'static str, Value)> {
        let addresses = self
            .addresses
            .iter()
            .map(|(address, prefix)| item(&[("address", *address)], *prefix));
        let routes = self.routes.iter().map(|(dest, prefix, hop)| {
            let mut fields = vec![("dest", *dest)];
            fields.extend((!hop.is_empty()).then_some(("next-hop", *hop)));
            item(&fields, *prefix)
        });

        vec![
            ("AddressData", dicts(addresses.collect())),
            ("RouteData", dicts(routes.collect())),
            ("Gateway", string(self.gateway)),
        ]
    }
}
