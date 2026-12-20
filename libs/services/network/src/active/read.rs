//! Active connections read from the mirrored NetworkManager objects.

use super::{ActiveConnection, ActiveNetworks, Gateway, Kind, WifiAccess};
use crate::{
    ACTIVE, DEVICE, DHCP4, IP4, IP6, NM, NeighborTable, Prefix, ROOT, Ssid, WIFI, ethernet::field,
    model::access_point,
};
use std::net::IpAddr;
use stilra_dbus::{
    Value,
    object_manager::{Objects, Properties},
};

const STATE_ACTIVATING: u32 = 1;
const STATE_ACTIVATED: u32 = 2;
const TUNNELS: [&str; 4] = ["vpn", "wireguard", "tun", "ip-tunnel"];

/// All connections that are up or coming up. Unknown while NetworkManager's objects are
/// missing or a connection lacks the properties that identify it.
pub(super) fn networks(objects: &Objects, neighbors: &NeighborTable) -> ActiveNetworks {
    if objects.get(ROOT, NM).is_none() {
        return ActiveNetworks::Unknown;
    }

    let mut connections = Vec::new();

    for (path, props) in objects.all(ACTIVE) {
        match props.number("State") {
            Some(STATE_ACTIVATING | STATE_ACTIVATED) => {}
            Some(_) => continue,
            None => return ActiveNetworks::Unknown,
        }

        match connection(objects, neighbors, path, props) {
            Some(connection) => connections.push(connection),
            None => return ActiveNetworks::Unknown,
        }
    }

    connections.sort_by(|a, b| {
        b.default_route
            .cmp(&a.default_route)
            .then(a.path.cmp(&b.path))
    });

    ActiveNetworks::Known(connections)
}

fn connection(
    objects: &Objects,
    neighbors: &NeighborTable,
    path: &str,
    props: &Properties,
) -> Option<ActiveConnection> {
    let type_name = props.string("Type")?;
    let tunnel = props.flag("Vpn") == Some(true) || TUNNELS.contains(&type_name);
    let kind = match type_name {
        "802-11-wireless" => Kind::Wifi,
        "802-3-ethernet" => Kind::Ethernet,
        _ => Kind::Other,
    };
    let device = props
        .paths("Devices")
        .next()
        .and_then(|device| Some((device, objects.get(device, DEVICE)?)));
    let interface = device
        .filter(|_| props.flag("Vpn") != Some(true))
        .and_then(|(_, device)| interface(device))
        .map(str::to_owned);

    let mut connection = ActiveConnection {
        path: path.into(),
        uuid: props.string("Uuid")?.into(),
        name: props.string("Id").unwrap_or_default().into(),
        kind,
        type_name: type_name.into(),
        tunnel,
        activated: props.number("State") == Some(STATE_ACTIVATED),
        default_route: props.flag("Default") == Some(true) || props.flag("Default6") == Some(true),
        interface,
        wifi: None,
        prefixes: Vec::new(),
        addresses: Vec::new(),
        gateways: Vec::new(),
        dhcp_server: linked(props, "Dhcp4Config")
            .and_then(|config| objects.get(config, DHCP4))
            .and_then(dhcp_server),
        lldp: device.and_then(|(_, device)| lldp(device)),
    };

    if kind == Kind::Wifi {
        connection.wifi = wifi(objects, props, device.map(|(path, _)| path));
    }

    for (key, interface) in [("Ip4Config", IP4), ("Ip6Config", IP6)] {
        let config = linked(props, key).and_then(|config| objects.get(config, interface));

        if let Some(config) = config {
            connection.prefixes.extend(prefixes(config));
            connection.addresses.extend(addresses(config));
            connection.gateways.extend(gateway(config));
        }
    }

    connection.prefixes.sort();
    connection.prefixes.dedup();

    if !tunnel && let Some(interface) = &connection.interface {
        for gateway in &mut connection.gateways {
            gateway.mac = neighbors.mac(interface, gateway.ip);
        }
    }

    if tunnel {
        connection.gateways.clear();
    }

    Some(connection)
}

/// The lease's server identifier, as NetworkManager reports the DHCP options.
fn dhcp_server(config: &Properties) -> Option<IpAddr> {
    match field(config.get("Options")?, "dhcp_server_identifier")? {
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

/// `chassis-id/port-id` of the first LLDP neighbour. Bounded, printable text only.
fn lldp(device: &Properties) -> Option<String> {
    let neighbour = items(device.get("LldpNeighbors")).first()?;
    let text = |key| match field(neighbour, key) {
        Some(Value::String(text))
            if (1..=255).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_graphic()) =>
        {
            Some(text.as_str())
        }
        _ => None,
    };
    Some(format!("{}/{}", text("chassis-id")?, text("port-id")?))
}

fn interface(device: &Properties) -> Option<&str> {
    ["IpInterface", "Interface"]
        .into_iter()
        .filter_map(|key| device.string(key))
        .find(|name| !name.is_empty())
}

/// An object path property that points at an object ("/" means none).
fn linked<'a>(props: &'a Properties, key: &str) -> Option<&'a str> {
    props.string(key).filter(|path| *path != "/")
}

/// The device's current access point, else the one the connection was activated with.
fn wifi(objects: &Objects, active: &Properties, device: Option<&str>) -> Option<WifiAccess> {
    let current = device
        .and_then(|device| objects.get(device, WIFI))
        .and_then(|wifi| linked(wifi, "ActiveAccessPoint"));
    let point = current.or_else(|| linked(active, "SpecificObject"))?;
    let point = access_point(objects, point, device)?;

    Some(WifiAccess {
        ssid: Ssid::new(point.ssid().collect()),
        open: point.open,
    })
}

fn gateway(config: &Properties) -> Option<Gateway> {
    let ip = config.string("Gateway")?.parse().ok()?;

    Some(Gateway { ip, mac: None })
}

fn addresses(config: &Properties) -> impl Iterator<Item = IpAddr> + '_ {
    items(config.get("AddressData"))
        .iter()
        .filter_map(|item| match field(item, "address") {
            Some(Value::String(address)) => address.parse().ok(),
            _ => None,
        })
}

/// Address networks plus on-link routes, without host routes and the default route.
fn prefixes(config: &Properties) -> Vec<Prefix> {
    let mut found = Vec::new();

    for item in items(config.get("AddressData")) {
        found.extend(prefix(item, "address"));
    }

    for item in items(config.get("RouteData")) {
        let on_link = match field(item, "next-hop") {
            Some(Value::String(hop)) => hop.parse::<IpAddr>().is_ok_and(|hop| hop.is_unspecified()),
            _ => true,
        };

        found.extend(
            prefix(item, "dest").filter(|prefix| on_link && prefix.bits() > 0 && !prefix.is_host()),
        );
    }

    found
}

fn prefix(item: &Value, key: &str) -> Option<Prefix> {
    let Some(Value::String(address)) = field(item, key) else {
        return None;
    };
    let Some(Value::U32(bits)) = field(item, "prefix") else {
        return None;
    };

    Prefix::new(address.parse().ok()?, u8::try_from(*bits).ok()?)
}

fn items(list: Option<&Value>) -> &[Value] {
    match list {
        Some(Value::Array(_, items)) => items,
        _ => &[],
    }
}
