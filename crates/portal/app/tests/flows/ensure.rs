//! `wm-portal --ensure`: activation fallback without wm.
use crate::support::{Flow, string};

use shared_dbus::{Kind, Message, Value};

const ANY_OWNER_CHANGE: &str =
    "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged'";

#[test]
fn ensure_times_out_without_portal() {
    let mut flow = Flow::new();
    let ensure = flow.spawn(&["--ensure"], &[("WM_TEST_TIME_SCALE", "50")]);
    let status = flow.wait_exit(ensure);

    assert_eq!(status.code(), Some(1), "{}", flow.log(ensure));
}

#[test]
fn ensure_succeeds_once_portal_owns_its_name() {
    let mut flow = Flow::new();
    let frontend = flow.frontend();
    let watcher = flow.peer();
    let add_match = Message::bus("AddMatch", vec![string(ANY_OWNER_CHANGE)]);

    assert_eq!(flow.call(watcher, add_match).kind, Kind::Return);

    let ensure = flow.spawn(&["--ensure"], &[]);

    // A new unique name: `--ensure` is connected and waiting.
    flow.receive(watcher, |message| {
        matches!(
            message.body.as_slice(),
            [Value::String(name), Value::String(old), _] if name.starts_with(':') && old.is_empty()
        )
    });
    flow.start_portal(frontend, &[]);

    let status = flow.wait_exit(ensure);

    assert_eq!(status.code(), Some(0), "{}", flow.log(ensure));
}
