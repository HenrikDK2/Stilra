//! Grants file trouble: failed saves never end the portal.
use crate::support::{
    Flow, grant_id,
    screencast::{PICK_OUTPUT, Session},
    strings,
};

use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};
use stilra_dbus::Value;

const STORE: &str = "org.freedesktop.impl.portal.PermissionStore";
const APP: &str = "org.example.App";
const PORTAL_ENVIRONMENT: [(&str, &str); 2] = [
    ("WM_TEST_PORTAL_PICK", PICK_OUTPUT),
    ("WM_TEST_PORTAL_STREAMS", "1"),
];

/// Makes a directory read-only until dropped, so the sandbox can be removed
/// even when the flow fails.
struct ReadOnly(PathBuf);

impl ReadOnly {
    fn new(directory: PathBuf) -> Self {
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o500)).unwrap();

        Self(directory)
    }
}

impl Drop for ReadOnly {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o700));
    }
}

/// Unwritable state dir: Start answers persist_mode 0, revoke still reaches
/// wm and PermissionStore, the portal keeps serving.
#[test]
fn failed_saves_keep_the_portal_alive() {
    let mut flow = Flow::new();
    let frontend = flow.frontend();
    let store = flow.peer();

    flow.own(store, STORE);
    flow.attach_wm();
    flow.start_portal(frontend, &PORTAL_ENVIRONMENT);

    let saved = Session::new(frontend, "s1", APP).share(&mut flow, 2, None);
    let id = grant_id(&saved.results);
    let _read_only = ReadOnly::new(flow.sandbox.state_home().join("stilra"));
    let unsaved = Session::new(frontend, "s2", APP).share(&mut flow, 2, None);

    assert_eq!(unsaved.code, 0);
    assert_eq!(unsaved.results.get("persist_mode"), Some(&Value::U32(0)));
    assert!(!unsaved.results.contains_key("restore_data"));

    flow.wm().revoke_grant(&id);

    let list = flow.incoming(store, "List");

    flow.answer(store, &list, vec![strings(&[])]);
    flow.until(|flow| flow.wm.as_ref().unwrap().state.removed.contains(&id));
}

/// Picking the same source again replaces the grant; wm drops the old one.
#[test]
fn repick_replaces_grant() {
    let mut flow = Flow::new();
    let frontend = flow.frontend();

    flow.attach_wm();
    flow.start_portal(frontend, &PORTAL_ENVIRONMENT);

    let first = Session::new(frontend, "s1", APP).share(&mut flow, 2, None);
    let second = Session::new(frontend, "s2", APP).share(&mut flow, 2, None);
    let old = grant_id(&first.results);
    let new = grant_id(&second.results);

    assert_ne!(old, new);

    flow.until(|flow| flow.wm.as_ref().unwrap().state.grants.len() == 2);
    assert_eq!(flow.wm().state.removed, std::slice::from_ref(&old));

    let text = fs::read_to_string(flow.sandbox.grants_path()).unwrap();

    assert!(!text.contains(&old), "replaced grant kept: {text:?}");
    assert!(text.contains(&new), "new grant missing: {text:?}");
}

/// A grants file from a newer format survives: saves are refused, Start
/// answers persist_mode 0.
#[test]
fn unknown_grants_file_is_never_overwritten() {
    let mut flow = Flow::new();
    let frontend = flow.frontend();
    let path = flow.sandbox.grants_path();
    let future = "wm-share-grants 9\nfuture data\n";

    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, future).unwrap();
    flow.start_portal(frontend, &PORTAL_ENVIRONMENT);

    let started = Session::new(frontend, "s1", APP).share(&mut flow, 2, None);

    assert_eq!(started.code, 0);
    assert_eq!(started.results.get("persist_mode"), Some(&Value::U32(0)));
    assert!(!started.results.contains_key("restore_data"));
    assert_eq!(fs::read_to_string(&path).unwrap(), future);
}
