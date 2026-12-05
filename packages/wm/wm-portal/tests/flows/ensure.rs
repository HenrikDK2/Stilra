//! `wm-portal --ensure`: activation fallback without wm.
use crate::support::{Flow, PORTAL_NAME, PeerId, string};

use std::os::unix::net::UnixListener;
use stilra_dbus::{Kind, Message, Value};

const ANY_OWNER_CHANGE: &str =
    "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged'";

#[test]
fn ensure_times_out_without_portal() {
    let mut flow = Flow::new();
    let ensure = flow.spawn(&["--ensure"], &[("WM_TEST_TIME_SCALE", "50")]);
    let status = flow.wait_exit(ensure);

    assert_eq!(status.code(), Some(1), "{}", flow.log(ensure));
}

/// A compositor that accepts no requests cannot stretch the timeout.
#[test]
fn ensure_times_out_with_stuck_compositor() {
    let mut flow = Flow::new();
    let socket = flow.sandbox.directory.join("runtime/wayland-stuck");

    // Connections queue in the backlog; nothing ever answers.
    let _listener = UnixListener::bind(&socket).unwrap();
    let ensure = flow.spawn(
        &["--ensure"],
        &[
            ("WM_TEST_TIME_SCALE", "50"),
            ("WAYLAND_DISPLAY", "wayland-stuck"),
        ],
    );
    let status = flow.wait_exit(ensure);

    assert_eq!(status.code(), Some(1), "{}", flow.log(ensure));
}

/// Owner signals from anyone but the bus do not count.
#[test]
fn ensure_ignores_forged_owner_signal() {
    let mut flow = Flow::new();
    let watcher = watcher(&mut flow);
    let ensure = flow.spawn(&["--ensure"], &[("WM_TEST_TIME_SCALE", "50")]);
    let unique = new_connection(&mut flow, watcher);
    let body = vec![string(PORTAL_NAME), string(""), string(":1.999")];
    let mut forged = Message::signal(
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameOwnerChanged",
        body,
    );

    forged.destination = Some(unique);
    flow.send(watcher, forged);

    let status = flow.wait_exit(ensure);

    assert_eq!(status.code(), Some(1), "{}", flow.log(ensure));
}

#[test]
fn ensure_succeeds_once_portal_owns_its_name() {
    let mut flow = Flow::new();
    let frontend = flow.frontend();
    let watcher = watcher(&mut flow);
    let ensure = flow.spawn(&["--ensure"], &[]);

    new_connection(&mut flow, watcher);
    flow.start_portal(frontend, &[]);

    let status = flow.wait_exit(ensure);

    assert_eq!(status.code(), Some(0), "{}", flow.log(ensure));
}

/// A peer that sees every owner change on the bus.
fn watcher(flow: &mut Flow) -> PeerId {
    let watcher = flow.peer();
    let add_match = Message::bus("AddMatch", vec![string(ANY_OWNER_CHANGE)]);

    assert_eq!(flow.call(watcher, add_match).kind, Kind::Return);

    watcher
}

/// Waits for a new unique name (`--ensure` is connected and waiting) and
/// returns it.
fn new_connection(flow: &mut Flow, watcher: PeerId) -> String {
    let signal = flow.receive(watcher, |message| {
        matches!(
            message.body.as_slice(),
            [Value::String(name), Value::String(old), _] if name.starts_with(':') && old.is_empty()
        )
    });

    match signal.body.as_slice() {
        [Value::String(name), ..] => name.clone(),
        body => panic!("NameOwnerChanged body {body:?}"),
    }
}
