//! GlobalShortcuts v1: sessions, binds judged by wm, activation signals,
//! remembered triggers and an old wm without shortcuts.
use crate::support::{
    Flow, OBJECT_PATH, PORTAL_NAME, PeerId, SESSION, options, path, response, string,
    wm_shortcuts::BindRecord,
};

use stilra_dbus::{Kind, Message, Type, Value};

pub(super) const INTERFACE: &str = "org.freedesktop.impl.portal.GlobalShortcuts";
pub(super) const APP: &str = "org.example.Launcher";
pub(super) const HANDLE: &str = "/org/freedesktop/portal/desktop/session/1_1/keys";
pub(super) const ENVIRONMENT: [(&str, &str); 2] = [
    ("WM_TEST_PORTAL_PICK", "cancel"),
    ("WM_TEST_PORTAL_STREAMS", "1"),
];

pub(super) fn method(member: &str, body: Vec<Value>) -> Message {
    Message::call(PORTAL_NAME, OBJECT_PATH, INTERFACE, member, body)
}

/// A frontend that also listens to the shortcut signals.
pub(super) fn frontend(flow: &mut Flow) -> PeerId {
    let frontend = flow.frontend();
    let rule = format!("type='signal',interface='{INTERFACE}'");
    let reply = flow.call(frontend, Message::bus("AddMatch", vec![string(&rule)]));

    assert_eq!(reply.kind, Kind::Return);

    frontend
}

pub(super) fn create_session(flow: &mut Flow, frontend: PeerId, handle: &str) {
    let body = vec![
        path("/org/freedesktop/portal/desktop/request/1_1/create"),
        path(handle),
        string(APP),
        options(vec![]),
    ];

    let reply = flow.call(frontend, method("CreateSession", body));

    assert_eq!(response(&reply).code, 0);
}

/// `(id, description, preferred trigger)` as `a(sa{sv})`.
fn shortcuts(items: &[(&str, &str, &str)]) -> Value {
    let entries = items.iter().map(|(id, description, trigger)| {
        let mut properties = vec![("description", string(description))];

        if !trigger.is_empty() {
            properties.push(("preferred_trigger", string(trigger)));
        }

        Value::Struct(vec![string(id), options(properties)])
    });

    let dictionary = Type::Array(Box::new(Type::Entry(
        Box::new(Type::Basic('s')),
        Box::new(Type::Basic('v')),
    )));

    Value::Array(
        Type::Struct(vec![Type::Basic('s'), dictionary]),
        entries.collect(),
    )
}

pub(super) fn bind(
    flow: &mut Flow,
    frontend: PeerId,
    handle: &str,
    items: &[(&str, &str, &str)],
) -> Message {
    let body = vec![
        path("/org/freedesktop/portal/desktop/request/1_1/bind"),
        path(handle),
        shortcuts(items),
        string(""),
        options(vec![]),
    ];

    flow.call(frontend, method("BindShortcuts", body))
}

/// `(id, trigger_description)` of a response's `shortcuts`, sorted by id.
pub(super) fn listed(reply: &Message) -> Vec<(String, String)> {
    let response = response(reply);

    assert_eq!(response.code, 0);

    let Some(Value::Array(_, entries)) = response.results.get("shortcuts") else {
        panic!("no shortcuts in {:?}", response.results);
    };

    let mut listed: Vec<(String, String)> = entries
        .iter()
        .map(|entry| {
            let Value::Struct(fields) = entry else {
                panic!("shortcut entry {entry:?}");
            };

            let [Value::String(id), properties] = fields.as_slice() else {
                panic!("shortcut fields {fields:?}");
            };

            let properties = properties.as_dict_sv().unwrap();

            let Some(Value::String(trigger)) = properties.get("trigger_description") else {
                panic!("no trigger_description in {properties:?}");
            };

            assert!(properties.contains_key("description"));

            (id.clone(), trigger.clone())
        })
        .collect();

    listed.sort();

    listed
}

pub(super) fn pair(id: &str, trigger: &str) -> (String, String) {
    (id.to_owned(), trigger.to_owned())
}

pub(super) fn bind_record(id: &str, trigger: &str) -> BindRecord {
    BindRecord {
        session: HANDLE.into(),
        id: id.into(),
        trigger: trigger.into(),
    }
}

/// Bind judged by wm, list, activation signals, close.
#[test]
fn binds_activates_and_closes() {
    let mut flow = Flow::new();

    flow.attach_wm();
    flow.wm()
        .state
        .shortcuts
        .rejected
        .push("super+return".into());

    let frontend = frontend(&mut flow);

    flow.start_portal(frontend, &ENVIRONMENT);
    create_session(&mut flow, frontend, HANDLE);

    let reply = bind(
        &mut flow,
        frontend,
        HANDLE,
        &[
            ("toggle", "Toggle", "CTRL+ALT+a"),
            ("taken", "Taken", "LOGO+Return"),
            ("loose", "No trigger", ""),
        ],
    );

    // wm rejected "taken": it is left out. "loose" has no trigger to judge.
    assert_eq!(
        listed(&reply),
        [pair("loose", ""), pair("toggle", "Ctrl+Alt+A")]
    );

    let binds = flow.wm().state.shortcuts.binds.clone();

    assert_eq!(
        binds,
        [
            bind_record("toggle", "ctrl+alt+a"),
            bind_record("taken", "super+return")
        ]
    );

    let body = vec![
        path("/org/freedesktop/portal/desktop/request/1_1/list"),
        path(HANDLE),
    ];
    let reply = flow.call(frontend, method("ListShortcuts", body));

    assert_eq!(listed(&reply).len(), 2);

    flow.wm().shortcut_activated(HANDLE, "toggle", true);
    flow.wm().shortcut_activated(HANDLE, "toggle", false);

    for member in ["Activated", "Deactivated"] {
        let signal = flow.receive(frontend, |message| {
            message.member.as_deref() == Some(member)
        });

        let [Value::Path(session), Value::String(id), Value::U64(_), _] = signal.body.as_slice()
        else {
            panic!("{member} body {:?}", signal.body);
        };

        assert_eq!((session.as_str(), id.as_str()), (HANDLE, "toggle"));
    }

    let close = Message::call(PORTAL_NAME, HANDLE, SESSION, "Close", vec![]);

    assert_eq!(flow.call(frontend, close).kind, Kind::Return);
    flow.until(|flow| !flow.wm.as_ref().unwrap().state.shortcuts.unbinds.is_empty());
    assert_eq!(flow.wm().state.shortcuts.unbinds, [HANDLE]);

    // A closed session is gone.
    let body = vec![
        path("/org/freedesktop/portal/desktop/request/1_1/list"),
        path(HANDLE),
    ];
    let reply = flow.call(frontend, method("ListShortcuts", body));

    assert_eq!(response(&reply).code, 2);
}

/// A trigger bound once returns for the same app and shortcut after a portal
/// restart, whatever the app prefers now.
#[test]
fn bound_triggers_are_remembered_across_restart() {
    let mut flow = Flow::new();

    flow.attach_wm();

    let frontend = frontend(&mut flow);
    let first = flow.start_portal(frontend, &ENVIRONMENT);

    create_session(&mut flow, frontend, HANDLE);
    bind(
        &mut flow,
        frontend,
        HANDLE,
        &[("toggle", "Toggle", "CTRL+SHIFT+F5")],
    );
    flow.stop_portal(first, frontend);

    // The new portal gets a new wm connection.
    flow.attach_wm();
    flow.start_portal(frontend, &ENVIRONMENT);
    create_session(&mut flow, frontend, HANDLE);

    let reply = bind(&mut flow, frontend, HANDLE, &[("toggle", "Toggle", "")]);

    assert_eq!(listed(&reply), [pair("toggle", "Ctrl+Shift+F5")]);
    assert_eq!(
        flow.wm().state.shortcuts.binds,
        [bind_record("toggle", "ctrl+shift+f5")]
    );
}

/// A wm without wm_share_v1 v2 keeps the portal working with nothing bound.
#[test]
fn old_wm_binds_nothing() {
    let mut flow = Flow::new();

    flow.attach_wm_version(1);

    let frontend = frontend(&mut flow);

    flow.start_portal(frontend, &ENVIRONMENT);
    create_session(&mut flow, frontend, HANDLE);

    let reply = bind(
        &mut flow,
        frontend,
        HANDLE,
        &[("toggle", "Toggle", "CTRL+ALT+a")],
    );

    assert_eq!(listed(&reply), []);
    assert!(flow.wm().state.shortcuts.binds.is_empty());
}
