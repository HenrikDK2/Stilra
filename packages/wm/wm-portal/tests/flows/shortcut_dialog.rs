//! GlobalShortcuts approval: the dialog's answers (scripted with
//! `WM_TEST_PORTAL_BIND`), remembered or forgotten triggers, the NUM
//! modifier and the manage entry with its `ShortcutsChanged` signal.
use crate::support::{
    Flow, OBJECT_PATH, PORTAL_NAME, PeerId, response, string, wm_shortcuts::BindRecord,
};

use super::shortcuts::{
    APP, ENVIRONMENT, HANDLE, bind, bind_record, create_session, frontend, listed, method, pair,
};

use stilra_dbus::{Kind, Message, Value};

const MANAGE: &str = "org.stilra.PortalShortcuts";

/// Starts a portal whose dialog answers with `script`.
fn start(flow: &mut Flow, script: &str) -> PeerId {
    let frontend = frontend(flow);
    let mut environment = ENVIRONMENT.to_vec();

    environment.push(("WM_TEST_PORTAL_BIND", script));
    flow.attach_wm();
    flow.start_portal(frontend, &environment);
    create_session(flow, frontend, HANDLE);

    frontend
}

fn manage(flow: &mut Flow, frontend: PeerId, member: &str, arguments: &[&str]) -> Message {
    let body = arguments.iter().map(|argument| string(argument)).collect();

    flow.call(
        frontend,
        Message::call(PORTAL_NAME, OBJECT_PATH, MANAGE, member, body),
    )
}

/// `(id, trigger_description)` of the next `ShortcutsChanged`.
fn changed(flow: &mut Flow, frontend: PeerId) -> Vec<(String, String)> {
    let signal = flow.receive(frontend, |message| {
        message.member.as_deref() == Some("ShortcutsChanged")
    });

    let [Value::Path(session), Value::Array(_, entries)] = signal.body.as_slice() else {
        panic!("ShortcutsChanged body {:?}", signal.body);
    };

    assert_eq!(session, HANDLE);

    entries
        .iter()
        .map(|entry| {
            let Value::Struct(fields) = entry else {
                panic!("entry {entry:?}");
            };

            let [Value::String(id), properties] = fields.as_slice() else {
                panic!("fields {fields:?}");
            };

            let properties = properties.as_dict_sv().unwrap();

            let Some(Value::String(trigger)) = properties.get("trigger_description") else {
                panic!("no trigger_description in {properties:?}");
            };

            (id.clone(), trigger.clone())
        })
        .collect()
}

#[test]
fn deny_answers_cancelled_and_unbinds_the_tentative_trigger() {
    let mut flow = Flow::new();
    let frontend = start(&mut flow, "deny");

    let reply = bind(&mut flow, frontend, HANDLE, &[("a", "A", "CTRL+ALT+a")]);

    assert_eq!(response(&reply).code, 1);

    // wm judged the trigger first, then the portal withdrew it.
    assert_eq!(
        flow.wm().state.shortcuts.binds,
        [bind_record("a", "ctrl+alt+a"), bind_record("a", "")]
    );

    // Nothing was remembered: the app is asked again.
    let reply = bind(&mut flow, frontend, HANDLE, &[("a", "A", "")]);

    assert_eq!(response(&reply).code, 1);
}

#[test]
fn edited_trigger_is_bound_and_remembered() {
    let mut flow = Flow::new();
    let frontend = start(&mut flow, "edit a=CTRL+SHIFT+x");

    let reply = bind(&mut flow, frontend, HANDLE, &[("a", "A", "CTRL+ALT+a")]);

    assert_eq!(listed(&reply), [pair("a", "Ctrl+Shift+X")]);
    assert_eq!(
        flow.wm().state.shortcuts.binds,
        [
            bind_record("a", "ctrl+alt+a"),
            bind_record("a", "ctrl+shift+x")
        ]
    );

    // A second call restores the edit without asking: it would be denied.
    let reply = bind(&mut flow, frontend, HANDLE, &[("a", "A", "CTRL+ALT+a")]);

    assert_eq!(listed(&reply), [pair("a", "Ctrl+Shift+X")]);
}

#[test]
fn refused_edit_reopens_the_dialog() {
    let mut flow = Flow::new();
    let frontend = start(&mut flow, "edit a=CTRL+ALT+b");

    flow.wm().state.shortcuts.rejected.push("ctrl+alt+b".into());

    // The user picked a trigger wm owns: the dialog returns and is denied.
    let reply = bind(&mut flow, frontend, HANDLE, &[("a", "A", "CTRL+ALT+a")]);

    assert_eq!(response(&reply).code, 1);
}

#[test]
fn forgotten_choice_asks_again_after_restart() {
    let mut flow = Flow::new();
    let frontend = frontend(&mut flow);
    let mut environment = ENVIRONMENT.to_vec();

    environment.push(("WM_TEST_PORTAL_BIND", "forget"));
    flow.attach_wm();

    let first = flow.start_portal(frontend, &environment);

    create_session(&mut flow, frontend, HANDLE);
    bind(&mut flow, frontend, HANDLE, &[("a", "A", "CTRL+ALT+a")]);
    flow.stop_portal(first, frontend);

    // Remembered triggers skip the dialog; this one was not: a `deny`
    // portal answers 1 instead of restoring a trigger.
    let mut environment = ENVIRONMENT.to_vec();

    environment.push(("WM_TEST_PORTAL_BIND", "deny"));
    flow.attach_wm();
    flow.start_portal(frontend, &environment);
    create_session(&mut flow, frontend, HANDLE);

    let reply = bind(&mut flow, frontend, HANDLE, &[("a", "A", "")]);

    assert_eq!(response(&reply).code, 1);
}

#[test]
fn num_modifier_reaches_wm_and_the_description() {
    let mut flow = Flow::new();
    let frontend = start(&mut flow, "allow");

    let reply = bind(&mut flow, frontend, HANDLE, &[("n", "N", "NUM+CTRL+a")]);

    assert_eq!(listed(&reply), [pair("n", "Num+Ctrl+A")]);
    assert_eq!(
        flow.wm().state.shortcuts.binds,
        [BindRecord {
            session: HANDLE.into(),
            id: "n".into(),
            trigger: "num+ctrl+a".into(),
        }]
    );
}

#[test]
fn manage_edits_and_revokes_with_shortcuts_changed() {
    let mut flow = Flow::new();
    let frontend = start(&mut flow, "allow");

    bind(&mut flow, frontend, HANDLE, &[("a", "A", "CTRL+ALT+a")]);

    // Edit: wm accepts, the signal and the list carry the new trigger.
    let reply = manage(
        &mut flow,
        frontend,
        "SetTrigger",
        &[APP, "a", "CTRL+SHIFT+F5"],
    );

    assert_eq!(reply.kind, Kind::Return);
    assert_eq!(changed(&mut flow, frontend), [pair("a", "Ctrl+Shift+F5")]);

    let body = vec![
        crate::support::path("/org/freedesktop/portal/desktop/request/1_1/list"),
        crate::support::path(HANDLE),
    ];
    let reply = flow.call(frontend, method("ListShortcuts", body));

    assert_eq!(listed(&reply), [pair("a", "Ctrl+Shift+F5")]);

    // An edit wm refuses sends no signal and keeps the old trigger bound.
    flow.wm().state.shortcuts.rejected.push("ctrl+alt+z".into());
    manage(&mut flow, frontend, "SetTrigger", &[APP, "a", "CTRL+ALT+z"]);

    // wm refused it and the portal bound the old trigger again.
    flow.until(|flow| flow.wm.as_ref().unwrap().state.shortcuts.binds.len() >= 4);

    // Revoke: the shortcut stays listed, without trigger.
    manage(&mut flow, frontend, "Revoke", &[APP, "a"]);
    assert_eq!(changed(&mut flow, frontend), [pair("a", "")]);

    let binds = &flow.wm().state.shortcuts.binds;

    assert_eq!(binds.last(), Some(&bind_record("a", "")));

    // Garbage triggers are refused.
    let reply = manage(&mut flow, frontend, "SetTrigger", &[APP, "a", "NOPE+"]);

    assert_eq!(reply.kind, Kind::Error);
}
