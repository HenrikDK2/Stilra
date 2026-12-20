use super::*;

#[test]
fn broker_error_is_accepted_regardless_of_watch_lock() {
    let error = Message {
        kind: Kind::Error,
        flags: 0,
        serial: 1,
        path: None,
        interface: None,
        member: None,
        error_name: Some("org.freedesktop.DBus.Error.AccessDenied".into()),
        reply_serial: Some(7),
        destination: None,
        sender: Some(BROKER.into()),
        body: Vec::new(),
        fds: Vec::new(),
    };

    assert!(accepts_reply(&error, false));

    let non_broker_return = Message {
        kind: Kind::Return,
        sender: Some(BROKER.into()),
        ..error
    };
    assert!(!accepts_reply(&non_broker_return, false));
    assert!(accepts_reply(&non_broker_return, true));
}
