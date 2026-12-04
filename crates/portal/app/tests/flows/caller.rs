//! Caller check, Screenshot stub and portal properties.
use crate::support::{
    ACCESS_DENIED, Flow, OBJECT_PATH, PORTAL_NAME, SCREENCAST, SCREENSHOT, options, path, response,
    screencast::{PICK_OUTPUT, Session, property},
    string,
};

use shared_dbus::{Kind, Message, Value};

#[test]
fn only_the_frontend_may_call() {
    let mut flow = Flow::new();
    let frontend = flow.frontend();

    flow.start_portal(frontend, &[]);

    let stranger = flow.peer();
    let denied = Session::new(stranger, "s1", "org.example.App").create_reply(&mut flow);

    assert_eq!(denied.kind, Kind::Error);
    assert_eq!(denied.error_name.as_deref(), Some(ACCESS_DENIED));

    let created = Session::new(frontend, "s1", "org.example.App").create(&mut flow);

    assert_eq!(created.code, 0);
}

#[test]
fn start_fails_without_stream_handoff_and_screenshot_is_a_stub() {
    let mut flow = Flow::new();
    let frontend = flow.frontend();

    flow.start_portal(frontend, &[("WM_TEST_PORTAL_PICK", PICK_OUTPUT)]);

    let started = Session::new(frontend, "s1", "org.example.App").share(&mut flow, 2, None);

    assert_eq!(started.code, 2);

    let screenshot = Message::call(
        PORTAL_NAME,
        OBJECT_PATH,
        SCREENSHOT,
        "Screenshot",
        vec![
            path("/org/freedesktop/portal/desktop/request/1_1/shot"),
            string("org.example.App"),
            string(""),
            options(vec![]),
        ],
    );

    assert_eq!(response(&flow.call(frontend, screenshot)).code, 2);
}

#[test]
fn portal_properties() {
    let mut flow = Flow::new();
    let frontend = flow.frontend();

    flow.start_portal(frontend, &[]);

    let expected = [
        (SCREENCAST, "version", 6),
        (SCREENCAST, "AvailableSourceTypes", 3),
        (SCREENCAST, "AvailableCursorModes", 3),
        (SCREENSHOT, "version", 3),
    ];

    for (interface, name, value) in expected {
        let actual = property(&mut flow, frontend, interface, name);

        assert_eq!(actual, Value::U32(value), "{interface}.{name}");
    }
}
