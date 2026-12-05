use stilra_dbus::{Kind, Message, Type, Value};

pub const NAMES: [&str; 4] = [
    "org.freedesktop.NetworkManager",
    "org.bluez",
    "org.freedesktop.UPower",
    "org.freedesktop.login1",
];
const ROOT: &str = "/org/freedesktop/NetworkManager";
const WIFI: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
const PROFILE: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const BATTERY: &str = "org.freedesktop.UPower.Device";
const DISPLAY: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
pub fn string(text: &str) -> Value {
    Value::String(text.into())
}

fn path(text: &str) -> Value {
    Value::Path(text.into())
}

fn props(items: Vec<(&str, Value)>) -> Value {
    Value::dict_sv(items.into_iter().map(|(key, v)| (key.into(), v)))
}

fn dictionary(signature: &str, items: Vec<(Value, Value)>) -> Value {
    let Type::Array(entry) = Type::parse(signature).unwrap().remove(0) else {
        unreachable!()
    };

    Value::Array(
        *entry,
        items
            .into_iter()
            .map(|(k, v)| Value::Entry(Box::new(k), Box::new(v)))
            .collect(),
    )
}

/// An `aa{sv}` list of `address` entries, each with a `prefix` when given.
fn address_list(items: &[(&str, Option<u32>)]) -> Value {
    let item_type = Type::parse("a{sv}").unwrap().remove(0);
    let entries = items
        .iter()
        .map(|(address, prefix)| {
            let mut fields = vec![("address", string(address))];

            if let Some(prefix) = prefix {
                fields.push(("prefix", Value::U32(*prefix)));
            }

            props(fields)
        })
        .collect();

    Value::Array(item_type, entries)
}

fn object(object_path: &str, interface: &str, properties: Vec<(&str, Value)>) -> (Value, Value) {
    (
        path(object_path),
        dictionary("a{sa{sv}}", vec![(string(interface), props(properties))]),
    )
}

fn network() -> Value {
    dictionary(
        "a{oa{sa{sv}}}",
        vec![
            object(ROOT, NAMES[0], vec![("WirelessEnabled", Value::Bool(true))]),
            object(
                "/wifi",
                WIFI,
                vec![
                    ("ActiveAccessPoint", path("/ap")),
                    (
                        "AccessPoints",
                        Value::Array(Type::Basic('o'), vec![path("/ap")]),
                    ),
                ],
            ),
            object(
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
            ),
            object("/vpn", PROFILE, vec![]),
            object(
                "/eth",
                "org.freedesktop.NetworkManager.Device.Wired",
                vec![
                    ("Carrier", Value::Bool(true)),
                    ("Speed", Value::U32(2500)),
                    ("HwAddress", string("52:54:00:12:34:56")),
                ],
            ),
            object(
                "/eth",
                "org.freedesktop.NetworkManager.Device",
                vec![("Interface", string("enp3s0")), ("Ip4Config", path("/ip4"))],
            ),
            object(
                "/ip4",
                "org.freedesktop.NetworkManager.IP4Config",
                vec![
                    ("AddressData", address_list(&[("192.168.1.20", Some(24))])),
                    ("Gateway", string("192.168.1.1")),
                    ("NameserverData", address_list(&[("1.1.1.1", None)])),
                ],
            ),
        ],
    )
}

fn bluetooth() -> Value {
    dictionary(
        "a{oa{sa{sv}}}",
        vec![
            object(
                "/adapter",
                "org.bluez.Adapter1",
                vec![("Powered", Value::Bool(true))],
            ),
            object(
                "/headset",
                "org.bluez.Device1",
                vec![
                    ("Connected", Value::Bool(true)),
                    ("Alias", string("Headset")),
                    ("Adapter", path("/adapter")),
                ],
            ),
        ],
    )
}

pub fn battery_signal(percent: f64) -> Message {
    changed(
        DISPLAY,
        BATTERY,
        vec![("Percentage", Value::Double(percent))],
    )
}

fn changed(path: &str, interface: &str, properties: Vec<(&str, Value)>) -> Message {
    Message::signal(
        path,
        "org.freedesktop.DBus.Properties",
        "PropertiesChanged",
        vec![
            string(interface),
            props(properties),
            Value::Array(Type::Basic('s'), vec![]),
        ],
    )
}

/// NetworkManager drops the wireless device object.
pub fn wifi_removed() -> Message {
    Message::signal(
        "/org/freedesktop",
        "org.freedesktop.DBus.ObjectManager",
        "InterfacesRemoved",
        vec![
            path("/wifi"),
            Value::Array(Type::Basic('s'), vec![string(WIFI)]),
        ],
    )
}

/// NetworkManager lists a wireless device again.
pub fn wifi_added() -> Message {
    added(object(
        "/wifi",
        WIFI,
        vec![("AccessPoints", Value::Array(Type::Basic('o'), vec![]))],
    ))
}

/// UPower aggregate device `Type` change (2 battery, 1 line power).
pub fn battery_type(kind: u32) -> Message {
    changed(DISPLAY, BATTERY, vec![("Type", Value::U32(kind))])
}

pub fn saved_wifi() -> Message {
    added(object("/saved", PROFILE, vec![]))
}

fn added((path, interfaces): (Value, Value)) -> Message {
    Message::signal(
        "/org/freedesktop",
        "org.freedesktop.DBus.ObjectManager",
        "InterfacesAdded",
        vec![path, interfaces],
    )
}

pub fn respond(index: usize, msg: Message, backlight: &std::path::Path) -> Vec<Message> {
    if msg.kind != Kind::Call {
        return vec![];
    }

    let mut signals = Vec::new();

    let body = match (index, msg.member.as_deref().unwrap()) {
        (0, "GetManagedObjects") => vec![network()],
        (1, "GetManagedObjects") => vec![bluetooth()],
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
        (2, "GetAll") => vec![props(vec![
            ("IsPresent", Value::Bool(true)),
            ("Type", Value::U32(2)),
            ("Percentage", Value::Double(20.0)),
            ("State", Value::U32(2)),
            ("WarningLevel", Value::U32(3)),
            ("TimeToEmpty", Value::I64(90)),
        ])],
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
            signals.push(changed(
                msg.path.as_ref().unwrap(),
                interface,
                vec![(key, Value::Bool(false))],
            ));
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
            signals.push(added(object(
                "/active",
                "org.freedesktop.NetworkManager.Connection.Active",
                vec![("Connection", path("/vpn"))],
            )));
            assert_eq!(msg.body, [path("/vpn"), path("/"), path("/")]);
            vec![path("/active")]
        }
        call => panic!("unexpected call {call:?}"),
    };

    signals.push(msg.reply(body));

    signals
}
