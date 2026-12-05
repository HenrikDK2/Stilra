//! Restore data across a portal restart; forged or foreign grants fall back
//! to the picker.
use crate::support::{
    Flow, grant_id, restore_data,
    screencast::{PICK_OUTPUT, Session},
};

use stilra_dbus::Value;

const APP: &str = "org.example.App";
const FAKE_STREAMS: (&str, &str) = ("WM_TEST_PORTAL_STREAMS", "1");

#[test]
fn grant_survives_restart_for_its_app_only() {
    let mut flow = Flow::new();
    let frontend = flow.frontend();
    let first = flow.start_portal(
        frontend,
        &[("WM_TEST_PORTAL_PICK", PICK_OUTPUT), FAKE_STREAMS],
    );

    let started = Session::new(frontend, "s1", APP).share(&mut flow, 2, None);

    assert_eq!(started.code, 0);

    let id = grant_id(&started.results);

    flow.stop_portal(first, frontend);

    // Any picker run now cancels: response 0 proves the grant skipped it.
    flow.start_portal(frontend, &[("WM_TEST_PORTAL_PICK", "cancel"), FAKE_STREAMS]);

    let restored = Session::new(frontend, "s2", APP).share(&mut flow, 2, Some(restore_data(&id)));

    assert_eq!(restored.code, 0);
    assert_eq!(grant_id(&restored.results), id);
    assert_eq!(restored.results.get("persist_mode"), Some(&Value::U32(2)));

    let forged = "0123456789abcdef0123456789abcdef";
    let unknown = Session::new(frontend, "s3", APP).share(&mut flow, 2, Some(restore_data(forged)));

    assert_eq!(unknown.code, 1);

    let other_app = "org.example.Other";
    let foreign =
        Session::new(frontend, "s4", other_app).share(&mut flow, 2, Some(restore_data(&id)));

    assert_eq!(foreign.code, 1);
}

#[test]
fn restored_window_grant_matches_the_newest_literal_window() {
    use crate::support::{
        pipewire::DaemonOptions,
        wm_capture::{SourceSpec, ToplevelSpec},
    };

    let mut flow = Flow::new();
    let frontend = flow.frontend();
    flow.attach_wm();
    flow.attach_pipewire(DaemonOptions::default());

    let window = |handle, focus_serial, title: &str| ToplevelSpec {
        handle,
        focus_serial,
        app_id: "editor".into(),
        title: title.into(),
        output: "HEADLESS-1".into(),
    };

    flow.wm().state.capture.config.toplevels =
        vec![window(17, 1, "Notes*"), window(18, 2, "Notes-private")];

    let first = flow.start_portal(
        frontend,
        &[(
            "WM_TEST_PORTAL_PICK",
            r"2 toplevel:editor:Notes\* resize=resize",
        )],
    );
    let mut session = Session::new(frontend, "s1", APP);
    session.types = 2;
    let started = session.share(&mut flow, 2, None);
    assert_eq!(started.code, 0);
    assert_eq!(
        flow.wm().session(0).source,
        SourceSpec::Toplevel { handle: 17 }
    );

    let id = grant_id(&started.results);
    flow.stop_portal(first, frontend);
    flow.detach_wm();
    flow.attach_wm();
    flow.wm().state.capture.config.toplevels = vec![
        window(21, 1, "Notes*"),
        window(22, 2, "Notes*"),
        window(23, 3, "Notes-private"),
    ];
    flow.start_portal(frontend, &[("WM_TEST_PORTAL_PICK", "cancel")]);

    let mut session = Session::new(frontend, "s2", APP);
    session.types = 2;
    let restored = session.share(&mut flow, 2, Some(restore_data(&id)));
    assert_eq!(restored.code, 0);
    assert_eq!(grant_id(&restored.results), id);
    assert_eq!(
        flow.wm().session(0).source,
        SourceSpec::Toplevel { handle: 22 }
    );
}
