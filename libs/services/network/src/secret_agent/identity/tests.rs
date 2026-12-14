use super::*;
use crate::secret_agent::{AGENT, ALLOW_INTERACTION, PATH};
use std::os::unix::net::UnixListener;
use stilra_dbus::Type;

use crate::secret_agent::test_support as support;

fn settings(uuid: &str, identity: &str) -> Value {
    let connection = Value::dict_sv([
        ("uuid".into(), Value::String(uuid.into())),
        ("id".into(), Value::String("Fixture network".into())),
    ]);
    profile::dict(
        Type::Basic('s'),
        connection.ty(),
        [
            (Value::String("connection".into()), connection),
            (
                Value::String(profile::EAP.into()),
                Value::dict_sv([
                    ("identity".into(), Value::String(identity.into())),
                    ("password-flags".into(), Value::U32(1)),
                ]),
            ),
        ],
    )
}

fn request(interactive: bool, identity: &str) -> (UnixListener, SecretAgent) {
    let (listener, mut agent) = support::agent("identity");
    let flags = if interactive { ALLOW_INTERACTION } else { 0 };
    let mut call = Message::call(
        ":1.3",
        PATH,
        AGENT,
        "GetSecrets",
        vec![
            settings("fixture-uuid", identity),
            Value::Path("/profile/one".into()),
            Value::String(profile::EAP.into()),
            Value::Array(Type::Basic('s'), vec![]),
            Value::U32(flags),
        ],
    );
    call.serial = 9;
    call.sender = agent.owner.clone();
    agent.message(&mut call).unwrap();
    agent.active = agent.queue.pop_front();
    assert!(agent.active.is_some());
    (listener, agent)
}

fn respond(agent: &mut SecretAgent, body: Vec<Value>, error: Option<&str>) {
    let update = agent
        .active_get()
        .unwrap()
        .identity_update
        .as_ref()
        .unwrap();
    let mut call = Message::bus("GetAll", vec![]);
    call.serial = update.serial;
    let mut reply = match error {
        Some(error) => call.error(error, "Fixture profile update failure"),
        None => call.reply(body),
    };
    reply.sender = agent.owner.clone();
    assert!(agent.identity_reply(&mut reply).unwrap());
    reply.erase_body();
}

fn storage(agent: &mut SecretAgent) {
    respond(
        agent,
        vec![Value::dict_sv([
            ("Unsaved".into(), Value::Bool(false)),
            ("VersionId".into(), Value::U64(7)),
        ])],
        None,
    );
}

fn fallback(agent: &mut SecretAgent, interactive: bool) {
    if interactive {
        assert!(agent.active_get().unwrap().identity_update.is_none());
        let prompt = agent.prompt().unwrap();
        assert_eq!(prompt.identity, Some(""));
        assert!(!prompt.busy);
        assert_eq!(prompt.error, None);
    } else {
        assert!(agent.active.is_none());
        assert!(agent.prompt().is_none());
    }
}

#[test]
fn restore_replies_settle_identity_before_the_first_form() {
    let (_listener, mut agent) = request(true, "");
    agent.restore_identity("restored-account".into()).unwrap();
    assert!(agent.prompt().is_none());
    storage(&mut agent);
    assert!(agent.prompt().is_none());
    respond(&mut agent, vec![settings("fixture-uuid", "")], None);
    assert!(agent.prompt().is_none());
    respond(&mut agent, vec![Value::dict_sv([])], None);
    assert!(agent.prompt().is_none());
    let activations = profile::dict(Type::Basic('o'), settings("fixture-uuid", "").ty(), []);
    respond(&mut agent, vec![activations], None);

    let prompt = agent.prompt().unwrap();
    assert_eq!(prompt.identity, Some("restored-account"));
    assert!(!prompt.busy);
    assert!(agent.active_get().unwrap().identity_update.is_none());
}

#[test]
fn restore_errors_and_timeouts_resume_interactive_and_quiet_requests() {
    for interactive in [true, false] {
        for timeout in [true, false] {
            let (_listener, mut agent) = request(interactive, "");
            agent.restore_identity("restored-account".into()).unwrap();
            if timeout {
                agent.timer.set(0).unwrap();
                agent.identity_timeout().unwrap();
            } else {
                respond(
                    &mut agent,
                    vec![],
                    Some("org.freedesktop.NetworkManager.Settings.PermissionDenied"),
                );
            }
            fallback(&mut agent, interactive);
        }
    }
}

#[test]
fn malformed_restore_replies_and_changed_profiles_resume_the_request() {
    for interactive in [true, false] {
        for failure in ["storage", "settings", "changed-profile"] {
            let (_listener, mut agent) = request(interactive, "");
            agent.restore_identity("restored-account".into()).unwrap();
            let body = if failure == "storage" {
                vec![]
            } else {
                storage(&mut agent);
                if failure == "changed-profile" {
                    vec![settings("different-uuid", "")]
                } else {
                    vec![Value::String("Invalid settings fixture".into())]
                }
            };
            respond(&mut agent, body, None);
            fallback(&mut agent, interactive);
        }
    }
}

#[test]
fn malformed_user_edits_keep_the_existing_form_and_error() {
    for settings_reply in [false, true] {
        let (_listener, mut agent) = request(true, "original-account");
        agent
            .update_identity("edited-account".into(), Secrets::new(), false)
            .unwrap();
        if settings_reply {
            storage(&mut agent);
        }
        respond(&mut agent, vec![], None);

        let prompt = agent.prompt().unwrap();
        assert_eq!(prompt.identity, Some("original-account"));
        assert!(!prompt.busy);
        assert_eq!(
            prompt.error,
            Some(if settings_reply {
                "Could not read the current network profile."
            } else {
                "Could not determine whether the network profile is saved."
            })
        );
    }
}
