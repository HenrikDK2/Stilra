use super::*;
use std::os::unix::net::UnixStream;

#[test]
fn queued_signals_cap_rejects_overflow_with_invalid_data() {
    let (client, _server) = UnixStream::pair().unwrap();
    client.set_nonblocking(true).unwrap();
    let mut bus = Connection::for_test(client);
    let mut mirror = ObjectMirror::watch(&mut bus, "org.example.Svc", "/").unwrap();

    let mut owner_msg = Message::signal(
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameOwnerChanged",
        vec![
            Value::String("org.example.Svc".into()),
            Value::String(String::new()),
            Value::String(":1.99".into()),
        ],
    );
    owner_msg.sender = Some("org.freedesktop.DBus".into());
    assert!(
        mirror
            .dispatch(&mut bus, &mut owner_msg, |_, _| {})
            .unwrap()
    );
    assert!(mirror.snapshot.is_some());

    let make_signal = || {
        let mut msg = Message::signal("/obj", PROPS, "PropertiesChanged", vec![]);
        msg.sender = Some(":1.99".into());
        msg
    };

    for _ in 0..MAX_QUEUED_SIGNALS {
        let mut msg = make_signal();
        assert!(!mirror.dispatch(&mut bus, &mut msg, |_, _| {}).unwrap());
    }

    let mut overflow = make_signal();
    let err = mirror
        .dispatch(&mut bus, &mut overflow, |_, _| {})
        .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
}
