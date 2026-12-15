//! Wi-Fi connections: SSID, encryption and identity.

use super::{
    fixture::{Config, Connection, Fixture, UUID_WIFI},
    *,
};

fn wifi_fixture(ssid: &[u8], secured: bool) -> Fixture {
    let mut fixture = Fixture::new();
    let mut connection = Connection::new(1, UUID_WIFI, "802-11-wireless", "wlan0");
    connection.default = true;
    connection.ip4 = Some(Config {
        addresses: vec![("10.20.30.40", 24)],
        routes: vec![("10.20.30.0", 24, "")],
        gateway: "10.20.30.1",
    });
    connection.ip6 = Some(ipv6());
    fixture.connection(connection);
    fixture.join(1, ssid, secured);
    fixture
}

#[test]
fn wpa_wifi_reports_ssid_encryption_prefixes_and_gateway_mac() {
    let fixture = wifi_fixture(b"Home", true);
    let connection = only(&fixture, &neighbors("wlan0", "10.20.30.1", ROUTER));

    assert_eq!(connection.kind, Kind::Wifi);
    assert_eq!(connection.uuid, UUID_WIFI);
    assert_eq!(connection.name, "Home");
    assert_eq!(
        connection
            .addresses
            .first()
            .map(ToString::to_string)
            .as_deref(),
        Some("10.20.30.40")
    );
    assert_eq!(connection.interface.as_deref(), Some("wlan0"));
    assert!(connection.activated && connection.default_route && !connection.tunnel);
    let wifi = connection.wifi.as_ref().unwrap();
    assert_eq!((wifi.ssid.to_string(), wifi.open), ("Home".into(), false));
    assert_eq!(
        connection.prefixes,
        [
            prefix("10.20.30.0/24"),
            prefix("2001:db8:1::/64"),
            prefix("fe80::/64")
        ]
    );
    assert_eq!(connection.gateway_mac(), Mac::parse(ROUTER));
    assert_eq!(connection.gateways[1].ip.to_string(), "fe80::1");
    assert_eq!(connection.gateways[1].mac, None);
}

#[test]
fn wifi_identity_is_profile_and_ssid() {
    let table = neighbors("wlan0", "10.20.30.1", ROUTER);
    let home = only(&wifi_fixture(b"Home", true), &table)
        .identity()
        .unwrap();
    let again = only(&wifi_fixture(b"Home", true), &NeighborTable::default())
        .identity()
        .unwrap();
    let renamed = only(&wifi_fixture(b"Guest", true), &table)
        .identity()
        .unwrap();

    assert_eq!(
        home,
        Identity::Wifi {
            uuid: UUID_WIFI.into(),
            ssid: Ssid::new(b"Home".to_vec())
        }
    );
    assert_eq!(home, again, "the gateway does not matter for Wi-Fi");
    assert_ne!(home.key(), renamed.key());
    assert_eq!(home.key(), format!("wifi:{UUID_WIFI}:486f6d65"));
}

#[test]
fn open_wifi_is_open_and_still_has_an_identity() {
    let connection = only(&wifi_fixture(b"Cafe", false), &NeighborTable::default());

    assert!(connection.wifi.as_ref().unwrap().open);
    assert!(connection.identity().is_some());
}

#[test]
fn wifi_without_a_known_access_point_has_no_identity() {
    let mut fixture = Fixture::new();
    fixture.connection(Connection::new(1, UUID_WIFI, "802-11-wireless", "wlan0"));
    let connection = only(&fixture, &NeighborTable::default());

    assert_eq!(connection.kind, Kind::Wifi);
    assert!(connection.wifi.is_none() && connection.identity().is_none());
}

#[test]
fn ssid_bytes_need_not_be_text() {
    let connection = only(
        &wifi_fixture(&[0xff, 0x00, b'a'], true),
        &NeighborTable::default(),
    );

    assert_eq!(
        connection.identity().unwrap().key(),
        format!("wifi:{UUID_WIFI}:ff0061")
    );
}
