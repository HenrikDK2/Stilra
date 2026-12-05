//! wm's private connection: ready, environment push, app scopes, grant
//! mirror, revoke with PermissionStore cleanup, consent and wm exit.
use crate::support::{
    Flow, PORTAL_NAME, PeerId, grant_id, restore_data,
    screencast::{PICK_OUTPUT, Session},
    string, strings,
    wm::GrantRecord,
};

use stilra_dbus::{Kind, Type, Value};

const SYSTEMD: &str = "org.freedesktop.systemd1";
const STORE: &str = "org.freedesktop.impl.portal.PermissionStore";
const APP: &str = "discord";
const CONSENT_DENY: u32 = 3;

#[test]
fn wm_link_environment_scopes_grants_and_revoke() {
    let mut flow = Flow::new();
    let frontend = flow.frontend();
    let systemd = flow.peer();
    let store = flow.peer();

    flow.own(systemd, SYSTEMD);
    flow.own(store, STORE);
    flow.attach_wm();

    let portal = flow.start_portal(
        frontend,
        &[
            ("WM_TEST_PORTAL_PICK", PICK_OUTPUT),
            ("WM_TEST_PORTAL_STREAMS", "1"),
        ],
    );

    flow.until(|flow| flow.wm.as_ref().is_some_and(|wm| wm.state.ready));
    assert!(flow.has_owner(frontend, PORTAL_NAME));

    environment_push(&mut flow, systemd);
    app_scopes(&mut flow, systemd);

    let id = remembered_start(&mut flow, frontend);

    revoke(&mut flow, store, &id);

    flow.wm().consent_request("/usr/bin/firefox", "firefox");
    flow.until(|flow| !flow.wm.as_ref().unwrap().state.answers.is_empty());
    assert_eq!(flow.wm().state.answers, [CONSENT_DENY]);

    // The portal belongs to its wm: losing the connection ends it cleanly.
    flow.detach_wm();
    assert!(flow.wait_exit(portal).success(), "{}", flow.log(portal));
}

/// Config sent on bind applies before the first call: no grant, persist 0.
#[test]
fn remember_never_from_bind_applies_at_startup() {
    let mut flow = Flow::new();
    let frontend = flow.frontend();

    flow.attach_wm();
    flow.wm().state.never_remember = true;
    flow.start_portal(
        frontend,
        &[
            ("WM_TEST_PORTAL_PICK", PICK_OUTPUT),
            ("WM_TEST_PORTAL_STREAMS", "1"),
        ],
    );

    let started = Session::new(frontend, "s1", APP).share(&mut flow, 2, None);

    assert_eq!(started.code, 0);
    assert_eq!(started.results.get("persist_mode"), Some(&Value::U32(0)));
    assert!(!started.results.contains_key("restore_data"));
}

fn environment_push(flow: &mut Flow, systemd: PeerId) {
    let set = flow.incoming(systemd, "SetEnvironment");

    let [Value::Array(_, assignments)] = set.body.as_slice() else {
        panic!("SetEnvironment body {:?}", set.body);
    };

    let expected = [
        "XDG_CURRENT_DESKTOP=wm",
        "XDG_SESSION_TYPE=wayland",
        "NIXOS_OZONE_WL=1",
        "ELECTRON_OZONE_PLATFORM_HINT=auto",
    ];

    for assignment in expected {
        assert!(
            assignments.contains(&string(assignment)),
            "{assignment} in {assignments:?}"
        );
    }

    flow.answer(systemd, &set, vec![]);

    // No frontend unit here: the restart check ends.
    let get_unit = flow.incoming(systemd, "GetUnit");

    flow.send(
        systemd,
        get_unit.error("org.freedesktop.systemd1.NoSuchUnit", "none"),
    );
}

/// Name, mode and PIDs of the next StartTransientUnit.
fn transient_unit(flow: &mut Flow, systemd: PeerId) -> (String, String, Vec<Value>) {
    let start = flow.incoming(systemd, "StartTransientUnit");

    let [
        Value::String(name),
        Value::String(mode),
        Value::Array(_, properties),
        _,
    ] = start.body.as_slice()
    else {
        panic!("StartTransientUnit body {:?}", start.body);
    };

    let pids = properties.iter().find_map(|property| match property {
        Value::Struct(fields) if fields.first() == Some(&string("PIDs")) => match &fields[1] {
            Value::Variant(pids) => match pids.as_ref() {
                Value::Array(_, pids) => Some(pids.clone()),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    });

    let result = (name.clone(), mode.clone(), pids.expect("PIDs property"));

    flow.answer(
        systemd,
        &start,
        vec![Value::Path("/org/freedesktop/systemd1/job/1".into())],
    );

    result
}

/// `<prefix><16 hex>.scope`.
fn assert_scope_name(name: &str, prefix: &str) {
    let random = name
        .strip_prefix(prefix)
        .and_then(|rest| rest.strip_suffix(".scope"))
        .unwrap_or_else(|| panic!("unit {name:?} lacks {prefix:?}"));

    assert_eq!(random.len(), 16, "{name}");
    assert!(
        random.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "{name}"
    );
}

fn app_scopes(flow: &mut Flow, systemd: PeerId) {
    flow.wm().scope_request(4242, APP);

    let (name, mode, pids) = transient_unit(flow, systemd);

    assert_scope_name(&name, "app-wm-discord-");
    assert_eq!(mode, "fail");
    assert_eq!(pids, [Value::U32(4242)]);

    flow.wm().scope_request(4243, "org.example.my-app");

    let (name, _, _) = transient_unit(flow, systemd);

    assert_scope_name(&name, "app-wm-org.example.my\\x2dapp-");
}

/// Remember-until-revoked share; wm gets the grant mirrored.
fn remembered_start(flow: &mut Flow, frontend: PeerId) -> String {
    let started = Session::new(frontend, "s1", APP).share(flow, 2, None);

    assert_eq!(started.code, 0);

    let id = grant_id(&started.results);

    flow.until(|flow| !flow.wm.as_ref().unwrap().state.grants.is_empty());

    let grant = flow.wm().state.grants[0].clone();

    assert_eq!(
        grant,
        GrantRecord {
            id: id.clone(),
            app_key: APP.into(),
            label: grant.label.clone(),
            persist_mode: 2,
        }
    );

    id
}

/// `(a{sas} permissions, v data)` for one frontend restore token.
fn token_entry(grant: &str) -> Vec<Value> {
    let entry_type = Type::Entry(
        Box::new(Type::Basic('s')),
        Box::new(Type::Array(Box::new(Type::Basic('s')))),
    );
    let permissions = Value::Entry(Box::new(string(APP)), Box::new(strings(&["yes"])));

    vec![
        Value::Array(entry_type, vec![permissions]),
        Value::Variant(Box::new(restore_data(grant))),
    ]
}

fn revoke(flow: &mut Flow, store: PeerId, id: &str) {
    flow.wm().revoke_grant(id);

    let list = flow.incoming(store, "List");

    assert_eq!(list.body, [string("screencast")]);
    flow.answer(store, &list, vec![strings(&["other-token", "grant-token"])]);

    let first = flow.incoming(store, "Lookup");
    let second = flow.incoming(store, "Lookup");
    let lookups = [first, second];
    let lookup = |token: &str| {
        lookups
            .iter()
            .find(|call| call.body == [string("screencast"), string(token)])
            .unwrap_or_else(|| panic!("no Lookup for {token}"))
    };

    // The foreign token answers first: no delete may precede the next one.
    let other = "fedcba9876543210fedcba9876543210";

    flow.answer(store, lookup("other-token"), token_entry(other));
    flow.answer(store, lookup("grant-token"), token_entry(id));

    let delete = flow.receive(store, |message| message.kind == Kind::Call);

    assert_eq!(delete.member.as_deref(), Some("DeletePermission"));
    assert_eq!(
        delete.body,
        [string("screencast"), string("grant-token"), string(APP)]
    );
    flow.answer(store, &delete, vec![]);

    flow.until(|flow| !flow.wm.as_ref().unwrap().state.removed.is_empty());
    assert_eq!(flow.wm().state.removed, [id]);

    let text = std::fs::read_to_string(flow.sandbox.grants_path()).unwrap();

    assert!(!text.contains(id), "revoked grant kept: {text:?}");
}
