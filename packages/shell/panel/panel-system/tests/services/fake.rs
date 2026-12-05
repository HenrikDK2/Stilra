use super::wire::*;
use stilra_dbus::{Kind, Message, Type, Value, testing::FixtureObjects};

pub const NAMES: [&str; 4] = [
    "org.freedesktop.NetworkManager",
    "org.bluez",
    "org.freedesktop.UPower",
    "org.freedesktop.login1",
];
const ROOT: &str = "/org/freedesktop/NetworkManager";
pub const WIFI: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
pub const PROFILE: &str = "org.freedesktop.NetworkManager.Settings.Connection";
pub const BATTERY: &str = "org.freedesktop.UPower.Device";
pub const DISPLAY: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
pub fn objects(index: usize) -> FixtureObjects {
    let mut objects = FixtureObjects::new(if index == 0 { "/org/freedesktop" } else { "/" });

    match index {
        0 => {
            objects
                .insert(ROOT, NAMES[0], vec![("WirelessEnabled", Value::Bool(true))])
                .insert(
                    "/wifi",
                    WIFI,
                    vec![
                        ("ActiveAccessPoint", path("/ap")),
                        (
                            "AccessPoints",
                            Value::Array(Type::Basic('o'), vec![path("/ap")]),
                        ),
                    ],
                )
                .insert(
                    "/ap",
                    AP,
                    vec![
                        (
                            "Ssid",
                            Value::Array(Type::Basic('y'), vec![Value::Byte(b'A')]),
                        ),
                        ("Strength", Value::Byte(88)),
                        ("Flags", Value::U32(0)),
                        ("WpaFlags", Value::U32(0)),
                        ("RsnFlags", Value::U32(0)),
                    ],
                )
                .insert("/vpn", PROFILE, vec![])
                .insert(
                    "/eth",
                    "org.freedesktop.NetworkManager.Device.Wired",
                    vec![
                        ("Carrier", Value::Bool(true)),
                        ("Speed", Value::U32(2500)),
                        ("HwAddress", string("52:54:00:12:34:56")),
                    ],
                )
                .insert(
                    "/eth",
                    "org.freedesktop.NetworkManager.Device",
                    vec![
                        ("Interface", string("enp3s0")),
                        ("Ip4Config", path("/ip4")),
                        ("ActiveConnection", path("/active/ethernet")),
                    ],
                )
                .insert(
                    "/ip4",
                    "org.freedesktop.NetworkManager.IP4Config",
                    vec![
                        ("AddressData", address_list(&[("192.168.1.20", Some(24))])),
                        ("Gateway", string("192.168.1.1")),
                        ("NameserverData", address_list(&[("1.1.1.1", None)])),
                    ],
                );
        }
        1 => {
            objects
                .insert(
                    "/adapter",
                    "org.bluez.Adapter1",
                    vec![("Powered", Value::Bool(true))],
                )
                .insert(
                    "/headset",
                    "org.bluez.Device1",
                    vec![
                        ("Connected", Value::Bool(true)),
                        ("Alias", string("Headset")),
                        ("Adapter", path("/adapter")),
                    ],
                );
        }
        2 => {
            objects.insert(
                DISPLAY,
                BATTERY,
                [
                    ("IsPresent", Value::Bool(true)),
                    ("Type", Value::U32(2)),
                    ("Percentage", Value::Double(20.0)),
                    ("State", Value::U32(2)),
                    ("WarningLevel", Value::U32(3)),
                    ("TimeToEmpty", Value::I64(90)),
                ],
            );
        }
        _ => {}
    }

    objects
}

pub fn respond(
    index: usize,
    objects: &mut FixtureObjects,
    msg: Message,
    backlight: &std::path::Path,
) -> Vec<Message> {
    if msg.kind != Kind::Call {
        return vec![];
    }

    let mut signals = Vec::new();

    let body = match (index, msg.member.as_deref().unwrap()) {
        (0 | 1, "GetManagedObjects") => vec![objects.snapshot()],
        (0, "GetSettings") if msg.path.as_deref() == Some("/saved") => vec![dictionary(
            "a{sa{sv}}",
            vec![(
                string("802-11-wireless"),
                props(vec![(
                    "ssid",
                    Value::Array(Type::Basic('y'), vec![Value::Byte(b'A')]),
                )]),
            )],
        )],
        (0, "GetSettings") => vec![dictionary(
            "a{sa{sv}}",
            vec![(
                string("connection"),
                props(vec![("type", string("vpn")), ("id", string("office"))]),
            )],
        )],
        (2, "GetAll") => vec![objects.properties(DISPLAY, BATTERY).unwrap()],
        (3, "GetSessionByPID") => vec![path("/session")],
        (3, "SetBrightness") => {
            assert_eq!(msg.path.as_deref(), Some("/session"));
            assert_eq!(
                msg.body,
                [string("backlight"), string("panel"), Value::U32(6)]
            );
            std::fs::write(backlight, "6").unwrap();
            vec![]
        }
        (0 | 1, "Set") => {
            let [
                Value::String(interface),
                Value::String(key),
                Value::Variant(value),
            ] = msg.body.as_slice()
            else {
                panic!("invalid Set")
            };
            assert_eq!(**value, Value::Bool(false));
            signals.push(
                objects
                    .set(
                        msg.path.as_ref().unwrap(),
                        interface,
                        key,
                        Value::Bool(false),
                    )
                    .unwrap(),
            );
            vec![]
        }
        (0, "RequestScan") => {
            assert_eq!(msg.path.as_deref(), Some("/wifi"));
            assert_eq!(msg.body, [Value::dict_sv([])]);
            vec![]
        }
        (0, "AddAndActivateConnection") => {
            assert_eq!(&msg.body[1..], [path("/wifi"), path("/ap")]);
            vec![path("/profile"), path("/active")]
        }
        (0, "ActivateConnection") if msg.body.first() == Some(&path("/saved")) => {
            assert_eq!(msg.body, [path("/saved"), path("/wifi"), path("/ap")]);
            vec![path("/wireless_active")]
        }
        (0, "DeactivateConnection") => {
            assert_eq!(msg.body, [path("/active")]);
            vec![]
        }
        (0, "ActivateConnection") => {
            signals.push(objects.add(
                "/active",
                "org.freedesktop.NetworkManager.Connection.Active",
                [("Connection", path("/vpn"))],
            ));
            assert_eq!(msg.body, [path("/vpn"), path("/"), path("/")]);
            vec![path("/active")]
        }
        call => panic!("unexpected call {call:?}"),
    };

    signals.push(msg.reply(body));

    signals
}
