//! The Settings wire contract, including the namespace request GTK sends on Wayland.

use super::s;
use std::collections::BTreeMap;
use stilra_journey::Journey;
use stilra_journey::portalshare::{Desk, Kind, Message, Type, Value};

const SETTINGS: &str = "org.freedesktop.impl.portal.Settings";
const APPEARANCE: &str = "org.freedesktop.appearance";
const DESKTOP: &str = "org.gnome.desktop.interface";
type Settings = BTreeMap<String, BTreeMap<String, Value>>;

pub(super) fn check(journey: &mut Journey, desk: &mut Desk) {
    let expected = expected();
    assert_eq!(
        read_all(journey, desk, &["org.gnome.*", APPEARANCE]),
        expected,
        "GTK's ReadAll request must receive appearance and antialiased font defaults"
    );

    for (namespace, values) in &expected {
        for (key, value) in values {
            let reply = call(journey, desk, "Read", vec![s(namespace), s(key)]);
            assert_eq!(
                reply.kind,
                Kind::Return,
                "Read {namespace}/{key}: {reply:?}"
            );
            assert_eq!(
                reply.body,
                [Value::Variant(Box::new(value.clone()))],
                "Read {namespace}/{key} must agree with ReadAll"
            );
        }
    }

    check_selectors(journey, desk, &expected);
    check_missing(journey, desk);
}

fn expected() -> Settings {
    BTreeMap::from([
        (
            APPEARANCE.into(),
            BTreeMap::from([
                ("color-scheme".into(), Value::U32(1)),
                (
                    "accent-color".into(),
                    Value::Struct(
                        [245.0 / 255.0, 165.0 / 255.0, 36.0 / 255.0]
                            .map(Value::Double)
                            .into(),
                    ),
                ),
            ]),
        ),
        (
            DESKTOP.into(),
            BTreeMap::from([
                ("font-antialiasing".into(), s("grayscale")),
                ("font-hinting".into(), s("slight")),
                ("text-scaling-factor".into(), Value::Double(1.0)),
            ]),
        ),
    ])
}

fn check_selectors(journey: &mut Journey, desk: &mut Desk, expected: &Settings) {
    let cases: &[(&[&str], &[&str])] = &[
        (&[], &[APPEARANCE, DESKTOP]),
        (&[""], &[APPEARANCE, DESKTOP]),
        (&["*"], &[APPEARANCE, DESKTOP]),
        (&["org.*"], &[APPEARANCE, DESKTOP]),
        (&[APPEARANCE], &[APPEARANCE]),
        (&["org.freedesktop.*"], &[APPEARANCE]),
        (&[DESKTOP], &[DESKTOP]),
        (&["org.gnome.*"], &[DESKTOP]),
        (&["org.gnome.desktop.interface*"], &[DESKTOP]),
        (&["org.gnome.*", DESKTOP, DESKTOP], &[DESKTOP]),
        (&["org.unknown", APPEARANCE], &[APPEARANCE]),
        (&["org.gnome"], &[]),
        (&["org.gnome.*.interface"], &[]),
        (&["org.gnome.desktop.interface.extra"], &[]),
        (&["org.unknown.*"], &[]),
    ];

    for &(selectors, namespaces) in cases {
        let wanted = namespaces
            .iter()
            .map(|&name| (name.to_owned(), expected[name].clone()))
            .collect::<Settings>();
        assert_eq!(
            read_all(journey, desk, selectors),
            wanted,
            "ReadAll namespace selection {selectors:?}"
        );
    }
}

fn check_missing(journey: &mut Journey, desk: &mut Desk) {
    for (namespace, key) in [
        (APPEARANCE, "font-antialiasing"),
        (DESKTOP, "color-scheme"),
        (DESKTOP, "missing"),
        ("org.gnome.*", "font-antialiasing"),
        ("org.unknown", "color-scheme"),
    ] {
        let reply = call(journey, desk, "Read", vec![s(namespace), s(key)]);
        assert_eq!(reply.kind, Kind::Error, "Read {namespace}/{key}: {reply:?}");
        assert_eq!(
            reply.error_name.as_deref(),
            Some("org.freedesktop.portal.Error.NotFound"),
            "Read {namespace}/{key}: {reply:?}"
        );
        assert_eq!(reply.body, [s("Setting not found")]);
    }
}

fn call(journey: &mut Journey, desk: &mut Desk, member: &str, body: Vec<Value>) -> Message {
    let serial = desk.send(Desk::impl_call(SETTINGS, member, body));
    desk.reply(journey, serial)
}

fn read_all(journey: &mut Journey, desk: &mut Desk, selectors: &[&str]) -> Settings {
    let reply = call(
        journey,
        desk,
        "ReadAll",
        vec![Value::Array(
            Type::Basic('s'),
            selectors.iter().map(|name| s(name)).collect(),
        )],
    );
    assert_eq!(reply.kind, Kind::Return, "ReadAll {selectors:?}: {reply:?}");
    let [Value::Array(entry_type, entries)] = reply.body.as_slice() else {
        panic!("ReadAll body {reply:?}");
    };
    assert_eq!(entry_type.signature(), "{sa{sv}}");
    let mut namespaces = Settings::new();

    for entry in entries {
        let Value::Entry(namespace, values) = entry else {
            panic!("ReadAll namespace {entry:?}");
        };
        let Value::String(namespace) = namespace.as_ref() else {
            panic!("ReadAll namespace name {namespace:?}");
        };
        let values = values
            .as_dict_sv()
            .expect("a dictionary of variant settings")
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value.clone()))
            .collect();
        assert!(
            namespaces.insert(namespace.clone(), values).is_none(),
            "ReadAll returned duplicate namespace {namespace}"
        );
    }

    namespaces
}
