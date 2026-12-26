mod bus;
mod fixture;
mod wifi;

use super::{ActiveConnection, ActiveNetworks, Kind, read};
use crate::{Identity, Mac, NeighborTable, Prefix, Ssid};
use fixture::{Config, Connection, Fixture, UUID_WIRED};

const ROUTER: &str = "ac:84:c6:da:2b:20";
const OTHER_ROUTER: &str = "02:11:22:33:44:55";

fn neighbors(interface: &str, ip: &str, mac: &str) -> NeighborTable {
    NeighborTable::from_arp(&format!(
        "IP address HW type Flags HW address Mask Device\n{ip} 0x1 0x2 {mac} * {interface}\n"
    ))
}

fn prefix(text: &str) -> Prefix {
    let (address, bits) = text.split_once('/').unwrap();
    Prefix::new(address.parse().unwrap(), bits.parse().unwrap()).unwrap()
}

fn lan() -> Config {
    Config {
        addresses: vec![("192.168.0.146", 24)],
        routes: vec![
            ("192.168.0.0", 24, ""),
            ("192.168.0.1", 32, ""),
            ("0.0.0.0", 0, "192.168.0.1"),
            ("203.0.113.9", 32, "192.168.0.1"),
        ],
        gateway: "192.168.0.1",
    }
}

fn ipv6() -> Config {
    Config {
        addresses: vec![("2001:db8:1::5", 64), ("fe80::dfb5:82df:3785:1ecb", 64)],
        routes: vec![
            ("2001:db8:1::", 64, ""),
            ("fe80::", 64, ""),
            ("::", 0, "fe80::1"),
        ],
        gateway: "fe80::1",
    }
}

fn wired(gateway: &'static str) -> Connection {
    let mut connection = Connection::new(2, UUID_WIRED, "802-3-ethernet", "enp4s0");
    connection.ip4 = Some(Config { gateway, ..lan() });
    connection
}

fn read_all(fixture: &Fixture, table: &NeighborTable) -> Vec<ActiveConnection> {
    match read::networks(&fixture.mirrored(), table) {
        ActiveNetworks::Known(connections) => connections,
        ActiveNetworks::Unknown => panic!("expected a known state"),
    }
}

fn only(fixture: &Fixture, table: &NeighborTable) -> ActiveConnection {
    let mut connections = read_all(fixture, table);
    assert_eq!(connections.len(), 1);
    connections.remove(0)
}

#[test]
fn ethernet_identity_is_profile_and_gateway_mac() {
    let mut fixture = Fixture::new();
    fixture.connection(wired("192.168.0.1"));
    let connection = only(&fixture, &neighbors("enp4s0", "192.168.0.1", ROUTER));

    assert_eq!(connection.kind, Kind::Ethernet);
    assert_eq!(connection.wifi, None);
    assert_eq!(connection.prefixes, [prefix("192.168.0.0/24")]);
    assert_eq!(connection.gateway().unwrap().ip.to_string(), "192.168.0.1");
    assert_eq!(
        connection.identity(),
        Some(Identity::Ethernet {
            uuid: UUID_WIRED.into(),
            gateway_mac: Mac::parse(ROUTER).unwrap()
        })
    );
}

#[test]
fn a_changed_gateway_mac_is_a_new_identity() {
    let mut fixture = Fixture::new();
    fixture.connection(wired("192.168.0.1"));
    let before = only(&fixture, &neighbors("enp4s0", "192.168.0.1", ROUTER))
        .identity()
        .unwrap();
    let after = only(&fixture, &neighbors("enp4s0", "192.168.0.1", OTHER_ROUTER))
        .identity()
        .unwrap();
    let same = only(
        &fixture,
        &neighbors("enp4s0", "192.168.0.1", &ROUTER.to_uppercase()),
    )
    .identity()
    .unwrap();

    assert_ne!(before, after);
    assert_ne!(before.key(), after.key());
    assert_eq!(before.key(), same.key());
    assert_eq!(before.uuid(), after.uuid());
}

#[test]
fn ethernet_without_a_gateway_or_without_its_mac_has_no_identity() {
    let mut fixture = Fixture::new();
    fixture.connection(wired(""));
    let none = only(&fixture, &neighbors("enp4s0", "192.168.0.1", ROUTER));

    assert!(none.gateways.is_empty() && none.identity().is_none());
    assert_eq!(none.prefixes, [prefix("192.168.0.0/24")]);

    let mut fixture = Fixture::new();
    fixture.connection(wired("192.168.0.1"));
    let unresolved = only(&fixture, &neighbors("enp5s0", "192.168.0.1", ROUTER));

    assert_eq!(unresolved.gateway().unwrap().mac, None);
    assert!(unresolved.identity().is_none());
}

#[test]
fn ipv6_only_ethernet_has_on_link_prefixes_but_no_gateway_mac_yet() {
    let mut fixture = Fixture::new();
    let mut connection = Connection::new(2, UUID_WIRED, "802-3-ethernet", "enp4s0");
    connection.ip6 = Some(ipv6());
    fixture.connection(connection);
    let connection = only(&fixture, &neighbors("enp4s0", "192.168.0.1", ROUTER));

    assert_eq!(
        connection.prefixes,
        [prefix("2001:db8:1::/64"), prefix("fe80::/64")]
    );
    assert_eq!(connection.gateway().unwrap().ip.to_string(), "fe80::1");
    assert!(connection.identity().is_none());
}

#[test]
fn tunnels_are_other_and_carry_no_gateway_or_identity() {
    let mut fixture = Fixture::new();
    fixture.connection(wired("192.168.0.1"));
    let mut vpn = Connection::new(7, "77777777-0000-4000-8000-000000000000", "vpn", "enp4s0");
    vpn.vpn = true;
    vpn.default = true;
    vpn.ip4 = Some(Config {
        addresses: vec![("10.8.0.2", 24)],
        routes: vec![],
        gateway: "10.8.0.1",
    });
    fixture.connection(vpn);
    let mut tun = Connection::new(9, "99999999-0000-4000-8000-000000000000", "tun", "tun0");
    tun.ip4 = Some(Config {
        addresses: vec![("172.16.0.2", 16)],
        routes: vec![],
        gateway: "172.16.0.1",
    });
    fixture.connection(tun);

    let connections = read_all(&fixture, &neighbors("enp4s0", "10.8.0.1", ROUTER));
    let kinds: Vec<_> = connections
        .iter()
        .map(|c| (c.kind, c.tunnel, c.default_route))
        .collect();

    assert_eq!(
        kinds,
        [
            (Kind::Other, true, true),
            (Kind::Ethernet, false, false),
            (Kind::Other, true, false)
        ]
    );
    assert!(
        connections
            .iter()
            .all(|c| c.kind != Kind::Other || c.identity().is_none())
    );
    assert_eq!(
        (&connections[0].interface, connections[0].gateways.len()),
        (&None, 0)
    );
    assert_eq!(connections[0].prefixes, [prefix("10.8.0.0/24")]);
    assert_eq!(connections[2].interface.as_deref(), Some("tun0"));
    assert_eq!(connections[2].type_name, "tun");
}

#[test]
fn activating_connections_are_listed_as_unsettled_and_finished_ones_are_dropped() {
    let mut fixture = Fixture::new();
    let mut activating = wired("192.168.0.1");
    activating.state = 1;
    fixture.connection(activating);
    let mut gone = Connection::new(
        3,
        "33333333-0000-4000-8000-000000000000",
        "802-3-ethernet",
        "enp6s0",
    );
    gone.state = 4;
    fixture.connection(gone);
    let connections = read_all(&fixture, &NeighborTable::default());

    assert_eq!(connections.len(), 1);
    assert!(!connections[0].activated);
}

#[test]
fn no_active_connections_is_a_known_empty_list() {
    let fixture = Fixture::new();

    assert_eq!(
        read::networks(&fixture.mirrored(), &NeighborTable::default()),
        ActiveNetworks::Known(vec![])
    );
}

#[test]
fn missing_networkmanager_objects_are_unknown_not_empty() {
    let unknown = read::networks(
        &stilra_dbus::object_manager::Objects::default(),
        &NeighborTable::default(),
    );

    assert_eq!(unknown, ActiveNetworks::Unknown);
    assert_eq!(unknown.known(), None);
}

#[test]
fn a_connection_without_uuid_or_state_makes_the_whole_state_unknown() {
    let mut fixture = Fixture::new();
    fixture.put(
        "/org/freedesktop/NetworkManager/ActiveConnection/5",
        crate::ACTIVE,
        [
            ("Type", fixture::string("802-3-ethernet")),
            ("State", stilra_dbus::Value::U32(2)),
        ],
    );

    assert_eq!(
        read::networks(&fixture.mirrored(), &NeighborTable::default()),
        ActiveNetworks::Unknown
    );
}

#[test]
fn dhcp_server_lldp_and_ipv6_router_mac_are_read() {
    let mut fixture = Fixture::new();
    let mut connection = wired("192.168.0.1");
    connection.dhcp_server = Some("192.168.0.1");
    connection.lldp = Some(("ac:84:c6:da:2b:20", "port 3"));
    fixture.connection(connection);
    let wired = only(&fixture, &neighbors("enp4s0", "192.168.0.1", ROUTER));

    assert_eq!(wired.dhcp_server, "192.168.0.1".parse().ok());
    assert_eq!(wired.lldp, None, "unprintable port ids are dropped");

    let mut fixture = Fixture::new();
    let mut connection = Connection::new(2, UUID_WIRED, "802-3-ethernet", "enp4s0");
    connection.ip6 = Some(ipv6());
    connection.lldp = Some(("ac:84:c6:da:2b:20", "3"));
    fixture.connection(connection);
    let six = only(&fixture, &neighbors("enp4s0", "fe80::1", ROUTER));

    assert_eq!(six.dhcp_server, None);
    assert_eq!(six.lldp.as_deref(), Some("ac:84:c6:da:2b:20/3"));
    assert_eq!(six.gateway_mac(), Mac::parse(ROUTER));
    assert!(six.identity().is_some());
}
