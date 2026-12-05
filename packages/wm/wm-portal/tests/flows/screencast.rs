//! Pick, start, stream results, persist modes and the grants file.
use crate::support::{
    Flow, Response, grant_id, is_grant_id,
    screencast::{MONITOR, PICK_OUTPUT, Session},
};

use std::os::unix::fs::PermissionsExt;
use stilra_dbus::Value;

const APP: &str = "org.example.App";
const FAKE_STREAMS: (&str, &str) = ("WM_TEST_PORTAL_STREAMS", "1");
const PICK: (&str, &str) = ("WM_TEST_PORTAL_PICK", PICK_OUTPUT);

fn persist_mode(started: &Response) -> &Value {
    started.results.get("persist_mode").expect("persist_mode")
}

/// The single stream: node id and its properties.
fn only_stream(started: &Response) -> (u32, std::collections::BTreeMap<String, Value>) {
    let Some(Value::Array(_, streams)) = started.results.get("streams") else {
        panic!("no streams in {:?}", started.results);
    };

    let [Value::Struct(fields)] = streams.as_slice() else {
        panic!("streams {streams:?}");
    };

    let [Value::U32(node), properties] = fields.as_slice() else {
        panic!("stream {fields:?}");
    };

    (*node, crate::support::dict(properties))
}

fn pair(first: i32, second: i32) -> Value {
    Value::Struct(vec![Value::I32(first), Value::I32(second)])
}

#[test]
fn pick_starts_stream_and_remembers_grant() {
    let mut flow = Flow::new();
    let frontend = flow.frontend();

    flow.start_portal(frontend, &[PICK, FAKE_STREAMS]);

    let started = Session::new(frontend, "s1", APP).share(&mut flow, 2, None);

    assert_eq!(started.code, 0);

    // First session: ticket 1, fake node 101, serial 1001.
    let (node, properties) = only_stream(&started);

    assert_eq!(node, 101);
    assert_eq!(properties.get("size"), Some(&pair(1920, 1080)));
    assert_eq!(properties.get("source_type"), Some(&Value::U32(MONITOR)));
    assert_eq!(properties.get("pipewire-serial"), Some(&Value::U64(1001)));
    assert_eq!(persist_mode(&started), &Value::U32(2));

    let id = grant_id(&started.results);

    assert!(is_grant_id(&id), "grant id {id:?}");

    let grants_path = flow.sandbox.grants_path();
    let mode = std::fs::metadata(&grants_path)
        .unwrap()
        .permissions()
        .mode();
    let text = std::fs::read_to_string(&grants_path).unwrap();
    let mut lines = text.lines();

    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(lines.next(), Some("wm-share-grants 1"));
    assert!(
        lines.any(|line| line.starts_with(&format!("{id}\t{APP}\t"))),
        "grants file {text:?}"
    );
}

#[test]
fn persist_needs_app_id_and_mode_one_stays_in_memory() {
    let mut flow = Flow::new();
    let frontend = flow.frontend();

    flow.start_portal(frontend, &[PICK, FAKE_STREAMS]);

    let anonymous = Session::new(frontend, "s1", "").share(&mut flow, 2, None);

    assert_eq!(anonymous.code, 0);
    assert_eq!(persist_mode(&anonymous), &Value::U32(0));
    assert!(!anonymous.results.contains_key("restore_data"));

    let session_only = Session::new(frontend, "s2", APP).share(&mut flow, 1, None);

    assert_eq!(session_only.code, 0);
    assert_eq!(persist_mode(&session_only), &Value::U32(1));

    let id = grant_id(&session_only.results);
    let text = std::fs::read_to_string(flow.sandbox.grants_path()).unwrap_or_default();

    assert!(!text.contains(&id), "mode 1 grant written: {text:?}");
}
