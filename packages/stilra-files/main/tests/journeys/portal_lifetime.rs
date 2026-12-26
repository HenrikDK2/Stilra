//! Exercise the installed activation command separately from the picker journeys.

use std::{fs, path::Path, process::Command};
use stilra_dbus::{
    Kind, Message, Value, owner_changed_rule,
    testing::{ScriptedPeer, TestBus},
};

const FRONTEND: &str = "org.freedesktop.portal.Desktop";
const BACKEND: &str = "org.freedesktop.impl.portal.desktop.files";
const SERVICE: &str = include_str!("../../data/org.freedesktop.impl.portal.desktop.files.service");

fn close(peer: &mut ScriptedPeer) -> Kind {
    let call = Message::call(
        BACKEND,
        "/org/freedesktop/portal/desktop/request/example/closed",
        "org.freedesktop.impl.portal.Request",
        "Close",
        vec![],
    );
    let serial = peer.bus.send(call).unwrap();
    peer.receive(|message| message.reply_serial == Some(serial))
        .kind
}

#[test]
fn replacing_the_portal_frontend_keeps_the_chooser_available_without_running_files() {
    let daemon = TestBus::start().expect("private session bus");
    let mut original = daemon.peer();
    let claim = original.bus.request_name(FRONTEND, 0).unwrap();
    assert_eq!(original.reply(claim).body, [Value::U32(1)]);
    let watch = original
        .bus
        .add_match(&owner_changed_rule(BACKEND))
        .unwrap();
    original.reply(watch);

    let files = Path::new(env!("CARGO_BIN_EXE_stilra-files"));
    let mut command = SERVICE
        .lines()
        .find_map(|line| line.strip_prefix("Exec=@bindir@/"))
        .unwrap()
        .split_whitespace();
    let portal = Path::new(env!("CARGO_BIN_EXE_stilra-files-portal"));
    assert_eq!(portal.file_name().unwrap(), command.next().unwrap());
    let mut backend = Command::new(portal)
        .args(command)
        .env_clear()
        .env("DBUS_STARTER_ADDRESS", daemon.address())
        .spawn()
        .unwrap();
    original.receive(|message| {
        message.member.as_deref() == Some("NameOwnerChanged")
            && message.body.first() == Some(&Value::String(BACKEND.into()))
    });
    assert_eq!(close(&mut original), Kind::Return);

    let mut replacement = daemon.peer();
    let queued = replacement.bus.request_name(FRONTEND, 0).unwrap();
    assert_eq!(replacement.reply(queued).body, [Value::U32(2)]);
    let release = Message::bus("ReleaseName", vec![Value::String(FRONTEND.into())]);
    let serial = original.bus.send(release).unwrap();
    original.reply(serial);
    assert_eq!(close(&mut original), Kind::Error);
    assert_eq!(close(&mut replacement), Kind::Return);

    let image = fs::read_link(format!("/proc/{}/exe", backend.id())).unwrap();
    drop(daemon);
    assert!(backend.wait().unwrap().success());
    assert_ne!(
        image,
        files.canonicalize().unwrap(),
        "Files stayed resident"
    );
}
