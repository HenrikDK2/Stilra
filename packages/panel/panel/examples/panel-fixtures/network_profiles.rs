use crate::wire::{dictionary, props, string};
use stilra_dbus::{Type, Value};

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
