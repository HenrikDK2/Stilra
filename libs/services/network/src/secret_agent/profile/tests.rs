use super::*;
use std::os::{
    linux::net::SocketAddrExt,
    unix::net::{SocketAddr, UnixListener},
};
use stilra_dbus::{Connection, Message};

// Also run with an allocation watcher that rejects the synthetic canary at
// free/realloc boundaries, including after an error and an unsent reply.
#[test]
fn pending_secret_copies() {
    let mut secrets = Secrets::new();
    secrets.insert("password".into(), "synthetic-erasure-canary".into());
    let mut queued = secrets.clone();
    queued.clear();
    assert_eq!(&*secrets["password"], "synthetic-erasure-canary");

    let name = format!("stilra-test-erasure-{}", std::process::id());
    let address = SocketAddr::from_abstract_name(&name).unwrap();
    let _listener = UnixListener::bind_addr(&address).unwrap();
    let mut bus = Connection::connect(&format!("unix:abstract={name}")).unwrap();
    bus.protect_credentials();
    let mut call = Message::bus("GetSecrets", vec![]);
    call.serial = 9;
    let mut bad = reply(VPN.into(), secrets.clone());
    bad.push(Value::String("invalid\0text".into()));
    assert!(bus.send(call.reply(bad)).is_err());

    let body = reply(VPN.into(), secrets);
    assert_eq!(body[0].ty().signature(), "a{sa{sv}}");
    assert!(bus.send(call.reply(body)).is_ok());
    // Drop while the server is still waiting for authentication.
    drop(bus);
}

fn settings(setting: &str, values: Vec<(String, Value)>) -> Value {
    let connection = Value::dict_sv([
        ("uuid".into(), Value::String("fixture-uuid".into())),
        ("id".into(), Value::String("Fixture network".into())),
    ]);
    dict(
        Type::Basic('s'),
        connection.ty(),
        [
            (Value::String("connection".into()), connection),
            (Value::String(setting.into()), Value::dict_sv(values)),
        ],
    )
}

#[test]
fn saved_identity_accompanies_only_its_persistable_credentials() {
    for (flags, password, identity, expected) in [
        (AGENT_OWNED, Some("fixture-password"), "account", 2),
        (AGENT_OWNED, None, "account", 0),
        (NOT_SAVED, Some("fixture-password"), "account", 0),
        (AGENT_OWNED, Some("fixture-password"), "", 1),
    ] {
        let mut properties = vec![
            ("identity".into(), Value::String(identity.into())),
            ("password-flags".into(), Value::U32(flags)),
        ];
        properties.extend(password.map(|value| ("password".into(), Value::String(value.into()))));
        let settings = settings(EAP, properties);
        let saved = Profile::parse(&settings).unwrap().saved();
        assert_eq!(saved.len(), expected);
        assert_eq!(
            saved
                .iter()
                .find(|(_, key, _)| key == "identity")
                .map(|(_, _, value)| &**value),
            (expected == 2).then_some(identity),
        );
    }
}

#[test]
fn saved_openvpn_identity_matches_the_new_credentials() {
    let settings = settings(
        VPN,
        vec![
            (
                "service-type".into(),
                Value::String(openvpn::SERVICE.into()),
            ),
            (
                "data".into(),
                dict_ss([
                    ("connection-type".into(), "password".into()),
                    ("username".into(), "updated-account".into()),
                    ("password-flags".into(), "1".into()),
                ]),
            ),
            (
                "secrets".into(),
                dict_ss([("password".into(), "fixture-password".into())]),
            ),
        ],
    );
    let saved = Profile::parse(&settings).unwrap().saved();
    assert_eq!(saved.len(), 2);
    assert_eq!(
        &*saved
            .iter()
            .find(|(_, key, _)| key == "username")
            .unwrap()
            .2,
        "updated-account"
    );
}

#[test]
fn another_setting_does_not_make_an_identity_persistable() {
    let mut settings = settings(
        WIFI,
        vec![
            ("key-mgmt".into(), Value::String("wpa-psk".into())),
            ("psk-flags".into(), Value::U32(AGENT_OWNED)),
            ("psk".into(), Value::String("fixture-password".into())),
        ],
    );
    let Value::Array(_, entries) = &mut settings else {
        unreachable!()
    };
    entries.push(Value::Entry(
        Box::new(Value::String(EAP.into())),
        Box::new(Value::dict_sv([
            ("identity".into(), Value::String("identity-only".into())),
            ("password-flags".into(), Value::U32(AGENT_OWNED)),
        ])),
    ));
    let saved = Profile::parse(&settings).unwrap().saved();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].0, WIFI);
    assert_eq!(saved[0].1, "psk");
}
