use super::*;
use crate::{INTERFACE, PATH, PLAYER, Player};
use std::cell::Cell;
use stilra_dbus::{Type, Value};

const NAME: &str = "org.mpris.MediaPlayer2.Test";
const OWNER: &str = ":1.1";

fn properties(title: &str, position: i64) -> Value {
    Value::dict_sv([
        (
            "Metadata".into(),
            Value::dict_sv([
                ("xesam:title".into(), Value::String(title.into())),
                ("mpris:trackid".into(), Value::Path("/track".into())),
                ("mpris:length".into(), Value::I64(120_000_000)),
            ]),
        ),
        ("PlaybackStatus".into(), Value::String("Paused".into())),
        ("Position".into(), Value::I64(position)),
        ("CanControl".into(), Value::Bool(true)),
        ("CanSeek".into(), Value::Bool(true)),
    ])
}

fn players(ready: bool) -> Players {
    let mut player = Player::new(NAME.into(), OWNER.into());
    player.update(&properties("before", 10), None);
    player.ready = ready;
    player.refresh.request(|| Ok(())).unwrap();
    let mut players = Players::default();
    players.players.insert(NAME.into(), player);

    players
}

fn request() -> Request {
    Request {
        name: NAME.into(),
        owner: OWNER.into(),
        application: false,
    }
}

fn reply(props: Value) -> Message {
    let mut reply = PLAYER.get_all(OWNER).reply(vec![props]);
    reply.sender = Some(OWNER.into());

    reply
}

fn changed(props: Value) -> Message {
    let mut signal = Message::signal(
        PATH,
        "org.freedesktop.DBus.Properties",
        "PropertiesChanged",
        vec![
            Value::String(INTERFACE.into()),
            props,
            Value::Array(Type::Basic('s'), Vec::new()),
        ],
    );
    signal.sender = Some(OWNER.into());

    signal
}

#[test]
fn refresh_requests_coalesce_until_the_pending_reply_releases_the_slot() {
    let mut refresh = Refresh::default();
    let sends = Cell::new(0);
    let send = || {
        sends.set(sends.get() + 1);
        Ok(())
    };
    refresh.request(send).unwrap();

    for _ in 0..8 {
        refresh.changed();
        refresh.request(send).unwrap();
    }

    assert_eq!(sends.get(), 1);
    assert_eq!(refresh.finish(), (false, true));
    refresh.request(send).unwrap();
    assert_eq!(sends.get(), 2);
    assert_eq!(refresh.finish(), (true, false));
}

#[test]
fn a_failed_send_does_not_reserve_the_refresh_slot() {
    let mut refresh = Refresh::default();
    assert!(
        refresh
            .request(|| Err(io::ErrorKind::BrokenPipe.into()))
            .is_err()
    );
    assert!(refresh.pending.is_none());
    refresh.request(|| Ok(())).unwrap();
    assert_eq!(refresh.finish(), (true, false));
}

#[test]
fn a_late_snapshot_cannot_undo_a_seeked_signal() {
    let mut players = players(true);
    let mut signal = Message::signal(PATH, INTERFACE, "Seeked", vec![Value::I64(80)]);
    signal.sender = Some(OWNER.into());
    let (changed, needed) = players.apply_player_signal(&signal);
    assert!(changed);
    assert!(needed.is_empty());

    let (changed, refetch) = players.complete_snapshot(request(), &reply(properties("before", 10)));
    assert!(!changed);
    assert!(refetch.is_some());
    assert_eq!(players.players[NAME].current_position_us(), 80);
}

#[test]
fn a_late_snapshot_preserves_new_metadata_and_a_fresh_one_keeps_its_seek_target() {
    let mut players = players(true);
    let signal = changed(properties("after", 42));
    assert!(players.apply_player_signal(&signal).0);
    let target = players.players[NAME].seek_target();

    let (changed, refetch) = players.complete_snapshot(request(), &reply(properties("before", 10)));
    assert!(!changed);
    assert!(refetch.is_some());
    assert_eq!(players.players[NAME].title, "after");
    assert_eq!(players.players[NAME].current_position_us(), 42);

    players
        .players
        .get_mut(NAME)
        .unwrap()
        .refresh
        .request(|| Ok(()))
        .unwrap();
    let (changed, refetch) = players.complete_snapshot(request(), &reply(properties("after", 43)));
    assert!(changed);
    assert!(refetch.is_none());
    assert_eq!(players.players[NAME].current_position_us(), 43);
    assert_eq!(players.players[NAME].seek_target(), target);
}

#[test]
fn initial_snapshots_invalidated_by_signals_stay_hidden_until_a_fresh_reply() {
    let mut players = players(false);
    let signal = changed(properties("after", 42));
    assert_eq!(players.apply_player_signal(&signal).1.len(), 1);
    let (changed, refetch) = players.complete_snapshot(request(), &reply(properties("before", 10)));
    assert!(!changed);
    assert!(refetch.is_some());
    assert_eq!(players.all().count(), 0);

    players
        .players
        .get_mut(NAME)
        .unwrap()
        .refresh
        .request(|| Ok(()))
        .unwrap();
    assert!(
        players
            .complete_snapshot(request(), &reply(properties("after", 42)))
            .0
    );
    assert_eq!(players.all().next().unwrap().title, "after");
}

#[test]
fn errors_release_the_slot_and_retry_only_when_new_work_arrived() {
    for dirty in [false, true] {
        let mut players = players(true);
        if dirty {
            players.apply_player_signal(&changed(properties("after", 42)));
        }
        let mut error = reply(properties("before", 10));
        error.kind = Kind::Error;
        let (changed, refetch) = players.complete_snapshot(request(), &error);
        assert!(!changed);
        assert_eq!(refetch.is_some(), dirty);
        assert!(players.players[NAME].refresh.pending.is_none());
        assert_eq!(
            players.players[NAME].title,
            if dirty { "after" } else { "before" }
        );
    }
}

#[test]
fn a_previous_owner_cannot_finish_the_new_owners_refresh() {
    let mut players = players(true);
    players.players.get_mut(NAME).unwrap().owner = ":1.2".into();
    let (changed, refetch) = players.complete_snapshot(request(), &reply(properties("old", 10)));
    assert!(!changed);
    assert!(refetch.is_none());
    assert!(players.players[NAME].refresh.pending.is_some());
    assert_eq!(players.players[NAME].title, "before");
}

#[test]
fn untracked_properties_do_not_trigger_refetch_and_retries_are_bounded() {
    let mut players = players(true);
    let signal = changed(Value::dict_sv([("Volume".into(), Value::Double(0.5))]));
    let (was_changed, needed) = players.apply_player_signal(&signal);
    assert!(!was_changed);
    assert!(needed.is_empty());

    let mut refresh = Refresh::default();
    for _ in 0..MAX_RETRIES {
        refresh.request(|| Ok(())).unwrap();
        refresh.changed();
        assert_eq!(refresh.finish(), (false, true));
    }
    refresh.request(|| Ok(())).unwrap();
    refresh.changed();
    assert_eq!(refresh.finish(), (true, false));

    // After cap-hit reset, a new refresh cycle can retry again.
    refresh.request(|| Ok(())).unwrap();
    refresh.changed();
    assert_eq!(refresh.finish(), (false, true));
}

#[test]
fn retry_cap_cannot_overwrite_newer_metadata_or_position() {
    let mut players = players(true);
    for index in 0..=MAX_RETRIES {
        players.apply_player_signal(&changed(properties("new", 42)));
        let (delivered, again) =
            players.complete_snapshot(request(), &reply(properties("old", 10)));
        assert!(!delivered);
        assert_eq!(again.is_some(), index < MAX_RETRIES);
        assert_eq!(players.players[NAME].title, "new");
        assert_eq!(players.players[NAME].current_position_us(), 42);
        players
            .players
            .get_mut(NAME)
            .unwrap()
            .refresh
            .request(|| Ok(()))
            .unwrap();
    }
    assert!(
        players
            .complete_snapshot(request(), &reply(properties("fresh", 43)))
            .0
    );
    assert_eq!(players.players[NAME].title, "fresh");
}
