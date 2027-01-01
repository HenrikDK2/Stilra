#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]
use super::*;
use std::{os::fd::AsFd, time::Duration};
use stilra_dbus::{
    Type,
    testing::{TestBus, dictionary},
};
use stilra_sys::event::wait_readable;

fn properties_changed(path: &str) -> Message {
    Message::signal(
        path,
        "org.freedesktop.DBus.Properties",
        "PropertiesChanged",
        vec![Value::String(UNIT.into()), Value::U32(0)],
    )
}

fn variant(text: &str) -> Value {
    Value::Variant(Box::new(Value::String(text.into())))
}

fn unit_properties(active: &str) -> Value {
    let wanted = Value::Variant(Box::new(Value::Array(
        Type::Basic('s'),
        vec![Value::String("multi-user.target".into())],
    )));
    dictionary(
        "a{sv}",
        [
            (Value::String("LoadState".into()), variant("loaded")),
            (Value::String("ActiveState".into()), variant(active)),
            (Value::String("UnitFileState".into()), variant("enabled")),
            (Value::String("WantedBy".into()), wanted),
        ],
    )
}

/// Drive the code under test until `done`, since its socket only advances when polled.
fn pump(
    units: &mut Units,
    poll: &Poll,
    mut done: impl FnMut(&Units, &[State]) -> bool,
) -> Vec<State> {
    let mut seen = Vec::new();
    for _ in 0..200 {
        while poll.try_wait().unwrap().is_some() {
            seen.extend(units.ready().unwrap());
        }
        if done(units, &seen) {
            return seen;
        }
        wait_readable(poll.as_fd(), Duration::from_millis(25)).unwrap();
    }
    panic!("the code under test made no progress");
}

#[test]
fn a_unit_change_is_answered_with_its_properties_and_other_units_are_never_heard() {
    let bus = TestBus::start().expect("service test requires a private D-Bus daemon");
    let poll = Arc::new(Poll::new().unwrap());
    let mut systemd = bus.peer();
    let serial = systemd.bus.request_name(SYSTEMD, 0).unwrap();
    systemd.reply(serial);
    let mut units = Units::with(bus.reconnecting_session(poll.clone(), 1)).unwrap();

    pump(&mut units, &poll, |_, _| {
        wait_readable(systemd.bus.as_fd(), Duration::ZERO).unwrap()
    });
    systemd.receive(|m| m.member.as_deref() == Some("Subscribe"));

    systemd
        .bus
        .send(properties_changed(
            "/org/freedesktop/systemd1/unit/sshd_2eservice",
        ))
        .unwrap();
    systemd.bus.send(properties_changed(UNITS[0].1)).unwrap();
    pump(&mut units, &poll, |units, _| !units.asked.is_empty());
    pump(&mut units, &poll, |_, _| {
        wait_readable(systemd.bus.as_fd(), Duration::ZERO).unwrap()
    });
    let call = systemd.receive(|m| m.member.as_deref() == Some("GetAll"));
    assert_eq!(
        call.path.as_deref(),
        Some(UNITS[0].1),
        "only the watched unit is queried"
    );
    systemd
        .bus
        .send(call.reply(vec![unit_properties("active")]))
        .unwrap();
    let seen = pump(&mut units, &poll, |_, seen| !seen.is_empty());
    assert_eq!(
        seen,
        [State {
            unit: "zerotierone.service",
            properties: "LoadState=loaded\nUnitFileState=enabled\nActiveState=active\nWantedBy=multi-user.target\n".into()
        }]
    );
}

#[test]
fn match_rules_are_scoped_to_one_path_and_the_systemd_sender() {
    let text = rule(UNITS[0].1);
    assert!(text.contains("sender='org.freedesktop.systemd1'"));
    assert!(text.contains("path='/org/freedesktop/systemd1/unit/zerotierone_2eservice'"));
    assert!(!text.contains("path_namespace"));
    assert_eq!(
        changed(&properties_changed(
            "/org/freedesktop/systemd1/unit/sshd_2eservice"
        )),
        None
    );
    assert_eq!(changed(&properties_changed(UNITS[1].1)), Some(UNITS[1].1));
    let mut call = properties_changed(UNITS[0].1);
    call.kind = Kind::Call;
    assert_eq!(changed(&call), None);
    let mut member = properties_changed(UNITS[0].1);
    member.member = Some("Other".into());
    assert_eq!(changed(&member), None);
}

#[test]
fn unit_properties_become_the_lines_the_unit_classifier_reads() {
    assert!(
        properties(&unit_properties("inactive"))
            .unwrap()
            .contains("ActiveState=inactive")
    );
    // Without the two states the classifier needs, there is nothing to report.
    let partial = dictionary(
        "a{sv}",
        [(Value::String("LoadState".into()), variant("loaded"))],
    );
    assert_eq!(properties(&partial), None);
    assert_eq!(properties(&Value::U32(1)), None);
    let not_found = dictionary(
        "a{sv}",
        [
            (Value::String("LoadState".into()), variant("not-found")),
            (Value::String("ActiveState".into()), variant("inactive")),
        ],
    );
    assert!(
        properties(&not_found)
            .unwrap()
            .contains("LoadState=not-found")
    );
}
