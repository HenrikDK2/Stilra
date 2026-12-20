use crate::wire::{dictionary, path, props, string};
use stilra_dbus::{Type, Value, testing::FixtureObjects};

/// Shots start with the VPN already up (`on`) or still activating (`connecting`).
pub fn seed_vpn(objects: &mut FixtureObjects, active: &str, interface: &str) {
    let state = match std::env::var("WM_TEST_PANEL_VPN").as_deref() {
        Ok("on") => 2,
        Ok("connecting") => 1,
        _ => return,
    };

    let properties = [
        ("Connection", path(VPN_PROFILE)),
        ("State", Value::U32(state)),
    ];
    objects.insert(active, interface, properties);
}

pub const VPN_PROFILE: &str = "/vpn";
pub const SAVED_PROFILE: &str = "/saved";

pub fn ssid_bytes(ssid: &str) -> Value {
    Value::Array(Type::Basic('y'), ssid.bytes().map(Value::Byte).collect())
}

pub fn settings(profile: &str) -> Value {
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

/// The `psk` a new-connection settings dictionary carries.
pub(super) fn find_psk(value: &Value) -> Option<String> {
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
