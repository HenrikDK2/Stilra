use super::Agent;
use crate::ADAPTER;
use stilra_dbus::{Value, object_manager::Objects};

const PATH: &str = "/org/bluez/hci1";

fn powered(objects: &mut Objects, value: Option<bool>) {
    objects.replace(
        PATH.into(),
        ADAPTER.into(),
        Value::dict_sv(value.map(|value| ("Powered".into(), Value::Bool(value)))),
    );
}

fn scanning() -> Agent {
    Agent {
        discovery: Some(PATH.into()),
        ..Agent::default()
    }
}

#[test]
fn owned_discovery_survives_power_invalidation_until_the_refresh_completes() {
    let mut objects = Objects::default();
    let mut agent = scanning();
    powered(&mut objects, Some(true));
    agent.sync_discovery(&objects);

    // The mirror removes an invalidated property before its GetAll reply arrives.
    powered(&mut objects, None);
    agent.sync_discovery(&objects);
    assert_eq!(agent.discovery.as_deref(), Some(PATH));

    powered(&mut objects, Some(true));
    agent.sync_discovery(&objects);
    assert_eq!(agent.discovery.as_deref(), Some(PATH));
}

#[test]
fn confirmed_power_off_and_adapter_removal_retire_discovery() {
    let mut objects = Objects::default();
    powered(&mut objects, Some(false));
    let mut agent = scanning();
    agent.sync_discovery(&objects);
    assert!(agent.discovery.is_none());

    let mut agent = scanning();
    objects.forget(PATH);
    agent.sync_discovery(&objects);
    assert!(agent.discovery.is_none());
}

#[test]
fn failed_or_malformed_refreshes_preserve_the_owned_session_and_its_stop_target() {
    let mut objects = Objects::default();
    powered(&mut objects, None);
    let mut agent = scanning();
    agent.sync_discovery(&objects);
    assert_eq!(agent.discovery.as_deref(), Some(PATH));

    // Completing a failed refresh leaves Powered unknown, without ending discovery.
    agent.sync_discovery(&objects);
    assert_eq!(agent.discovery.as_deref(), Some(PATH));
    assert_eq!(agent.discovery_target(&objects, false).unwrap(), Some(PATH));
    assert!(Agent::default().discovery_target(&objects, true).is_err());
}

#[test]
fn starting_requires_confirmed_power_and_stopping_requires_an_owned_session() {
    let mut objects = Objects::default();
    let agent = Agent::default();
    for value in [None, Some(false)] {
        powered(&mut objects, value);
        assert!(agent.discovery_target(&objects, true).is_err());
        assert!(agent.discovery_target(&objects, false).unwrap().is_none());
    }

    powered(&mut objects, Some(true));
    assert_eq!(agent.discovery_target(&objects, true).unwrap(), Some(PATH));
    assert!(
        scanning()
            .discovery_target(&objects, true)
            .unwrap()
            .is_none()
    );
}

#[test]
fn another_first_adapter_cannot_replace_the_owned_session() {
    let mut objects = Objects::default();
    powered(&mut objects, Some(true));
    objects.replace(
        "/org/bluez/hci0".into(),
        ADAPTER.into(),
        Value::dict_sv([("Powered".into(), Value::Bool(true))]),
    );
    let mut agent = scanning();
    agent.sync_discovery(&objects);
    assert_eq!(agent.discovery.as_deref(), Some(PATH));
    assert_eq!(agent.discovery_target(&objects, false).unwrap(), Some(PATH));
    assert!(agent.discovery_target(&objects, true).unwrap().is_none());
}

#[test]
fn snapshot_tracks_the_owned_adapter_until_stop() {
    let mut objects = Objects::default();
    powered(&mut objects, Some(true));
    objects.replace(
        "/org/bluez/hci0".into(),
        ADAPTER.into(),
        Value::dict_sv([("Powered".into(), Value::Bool(false))]),
    );
    let current = crate::Snapshot::current(&objects, Some(PATH)).unwrap();
    assert_eq!(current.adapter, PATH);
    assert!(current.discovering && current.powered);
    for owned in [None, Some("removed")] {
        let current = crate::Snapshot::current(&objects, owned).unwrap();
        assert_eq!(current.adapter, "/org/bluez/hci0");
        assert!(!current.discovering);
    }
}
