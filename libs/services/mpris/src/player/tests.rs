mod dictionary;
mod refresh;

use super::*;
use stilra_dbus::Type;

fn metadata(title: &str, length: i64) -> (String, Value) {
    (
        "Metadata".into(),
        Value::dict_sv([
            ("xesam:title".into(), Value::String(title.into())),
            ("mpris:length".into(), Value::I64(length)),
            (
                "mpris:trackid".into(),
                Value::Path("/browser/current".into()),
            ),
        ]),
    )
}

#[test]
fn live_duration_sentinels_cannot_be_used_as_a_seek_range() {
    let mut player = Player::new("browser".into(), ":1.1".into());
    for length in [-1, 0, i64::MAX - 1, i64::MAX] {
        player.update(&Value::dict_sv([metadata("stream", length)]), None);
        assert_eq!(player.length_us, None, "{length}");
    }
}

#[test]
fn reused_track_path_does_not_carry_position_into_a_new_title() {
    let mut player = Player::new("browser".into(), ":1.1".into());
    player.update(
        &Value::dict_sv([
            metadata("first", 120_000_000),
            ("Position".into(), Value::I64(60_000_000)),
        ]),
        None,
    );
    player.update(&Value::dict_sv([metadata("second", 120_000_000)]), None);
    assert_eq!(player.current_position_us(), 0);
}

fn recording() -> Player {
    let mut player = Player::new("browser".into(), ":1.1".into());
    player.update(
        &Value::dict_sv([
            metadata("concert", 120_000_000),
            ("PlaybackStatus".into(), Value::String("Playing".into())),
            ("CanControl".into(), Value::Bool(true)),
            ("CanPause".into(), Value::Bool(true)),
            ("CanSeek".into(), Value::Bool(true)),
            ("CanGoNext".into(), Value::Bool(true)),
        ]),
        None,
    );
    player
}

#[test]
fn capability_changes_cannot_enable_unadvertised_transport() {
    use crate::Transport;
    let mut player = recording();
    assert_eq!(player.transport_buttons(), [false, true, true]);
    assert!(player.command(Transport::Previous).is_none());
    player.update(
        &Value::dict_sv([
            ("CanGoPrevious".into(), Value::Bool(true)),
            ("CanGoNext".into(), Value::Bool(false)),
            ("PlaybackStatus".into(), Value::String("Paused".into())),
        ]),
        None,
    );
    assert_eq!(player.transport_buttons(), [true, false, false]);
    player.update(
        &Value::dict_sv([("CanControl".into(), Value::Bool(false))]),
        None,
    );
    assert_eq!(player.transport_buttons(), [false; 3]);
    assert!(player.seek_target().is_none());
}

#[test]
fn pending_seek_cannot_target_a_different_owner_or_reused_track() {
    use crate::Transport;
    let mut player = recording();
    let command = Transport::SetPosition(player.seek_target().unwrap(), i64::MAX);
    let msg = player.command(command).unwrap();
    assert_eq!(msg.destination.as_deref(), Some(":1.1"));
    assert_eq!(
        msg.body,
        [
            Value::Path("/browser/current".into()),
            Value::I64(119_999_999)
        ]
    );
    assert!(recording().command(command).is_none());
    player.update(
        &Value::dict_sv([metadata("another concert", 100_000_000)]),
        None,
    );
    assert!(player.command(command).is_none());
}

#[test]
fn missing_or_placeholder_track_stays_read_only() {
    let mut player = recording();
    for invalid in [
        None,
        Some("/org/mpris/MediaPlayer2/TrackList/NoTrack"),
        Some("invalid"),
    ] {
        player.track = invalid.map(str::to_owned);
        assert!(player.seek_target().is_none());
    }
}

#[test]
fn absolute_seek_uses_the_current_owner_and_only_its_seeked_updates_position() {
    use crate::{INTERFACE, PATH, PLAYER, Players, Transport};
    use stilra_dbus::{Kind, Message, testing::TestBus};

    let Some(bus) = TestBus::start() else { return };
    let mut host = bus.peer();
    let mut panel = bus.peer();
    let mut other = bus.peer();
    let name = "org.mpris.MediaPlayer2.Test";
    let serial = host.bus.request_name(name, 0).unwrap();
    let mut player = recording();
    player.playback = Playback::Paused;
    player.owner = host.reply(serial).destination.unwrap();
    player.name = name.into();
    player.ready = true;
    let target = player.seek_target().unwrap();
    let mut players = Players::default();
    players.players.insert(name.to_owned(), player);
    PLAYER.watch_signal(&mut panel.bus, "Seeked", None).unwrap();

    players
        .transport(
            &mut panel.bus,
            name,
            Transport::SetPosition(target, 45_000_000),
        )
        .unwrap();
    let call = host.receive(|msg| msg.kind == Kind::Call);
    assert_eq!(call.member.as_deref(), Some("SetPosition"));
    assert_eq!(
        call.body,
        [
            Value::Path("/browser/current".into()),
            Value::I64(45_000_000)
        ]
    );

    for (sender, accepted) in [(&mut other, false), (&mut host, true)] {
        sender
            .bus
            .send(Message::signal(
                PATH,
                INTERFACE,
                "Seeked",
                vec![Value::I64(45_000_000)],
            ))
            .unwrap();
        let reply = panel.receive(|msg| msg.member.as_deref() == Some("Seeked"));
        assert_eq!(players.dispatch(&mut panel.bus, &reply).unwrap(), accepted);
        let at = players.all().next().unwrap().current_position_us();
        assert_eq!(at, if accepted { 45_000_000 } else { 0 });
    }
}

#[test]
fn players_bound_retained_metadata_without_redirecting_actions() {
    use crate::{Players, Request, Transport};
    use stilra_dbus::{OwnerChange, testing::TestBus};

    let Some(bus) = TestBus::start() else { return };
    let mut panel = bus.peer();
    let mut players = Players {
        artwork_filter: Some(|url| url.starts_with("file://")),
        ..Players::default()
    };
    let owner = ":1.99".to_owned();
    let change = |index, present| OwnerChange {
        name: format!("org.mpris.MediaPlayer2.Test{index}"),
        previous: None,
        owner: if present { Some(owner.clone()) } else { None },
    };
    let large = "é".repeat(4096);
    let application = Value::dict_sv([("DesktopEntry".into(), Value::String(large.clone()))]);
    let fields = Value::dict_sv([
        ("xesam:title".into(), Value::String(large.clone())),
        (
            "xesam:artist".into(),
            Value::Array(Type::Basic('s'), vec![Value::String(large.clone()); 20]),
        ),
        (
            "mpris:artUrl".into(),
            Value::String(format!("file:///{large}")),
        ),
        (
            "mpris:trackid".into(),
            Value::Path(format!("/{}", "x".repeat(4096))),
        ),
        ("mpris:length".into(), Value::I64(60_000_000)),
    ]);
    let props = Value::dict_sv([
        ("Metadata".into(), fields),
        ("CanControl".into(), Value::Bool(true)),
        ("CanSeek".into(), Value::Bool(true)),
        ("CanGoNext".into(), Value::Bool(true)),
        ("PlaybackStatus".into(), Value::String("Playing".into())),
    ]);
    for index in 0..65 {
        let added = change(index, true);
        let request = |application| Request {
            name: added.name.clone(),
            owner: owner.clone(),
            application,
        };
        players
            .replace(&mut panel.bus, change(index, true))
            .unwrap();
        players.apply_snapshot(request(true), &application);
        players.apply_snapshot(request(false), &props);
    }
    assert_eq!(players.all().count(), 64);
    let url = format!("file:///{}", "a".repeat(4088));
    let local = Value::dict_sv([(
        "Metadata".into(),
        Value::dict_sv([
            ("mpris:artUrl".into(), Value::String(url.clone())),
            (
                "mpris:trackid".into(),
                Value::Path(format!("/{}", "x".repeat(4095))),
            ),
        ]),
    )]);
    let mut bytes = 0;
    for player in players.players.values_mut() {
        for size in [17, 2000, 37] {
            player.update(
                &Value::dict_sv([metadata(&"a".repeat(size), 60_000_000)]),
                None,
            );
            player.update(&props, players.artwork_filter);
        }
        assert_eq!(player.artists.len(), 16);
        assert!(player.art_url.is_none() && player.desktop_entry.is_none());
        assert!(player.seek_target().is_none());
        assert_eq!(player.title.len(), 1024);
        bytes +=
            player.title.capacity() + player.artists.iter().map(String::capacity).sum::<usize>();
        player.update(&local, players.artwork_filter);
        assert_eq!(player.art_url.as_deref(), Some(url.as_str()));
        bytes +=
            player.art_url.as_ref().unwrap().capacity() + player.track.as_ref().unwrap().capacity();
        player.update(&Value::dict_sv([metadata("concert", 120_000_000)]), None);
        assert_eq!(player.title, "concert");
        assert!(player.artists.is_empty());
        assert!(player.command(Transport::Next).is_some());
        assert!(player.seek_target().is_some());
    }
    assert!(bytes <= 64 * (1024 + 16 * 256 + 2 * 4096));
    players.replace(&mut panel.bus, change(0, false)).unwrap();
    players.replace(&mut panel.bus, change(65, true)).unwrap();
    assert!(players.players.contains_key(&change(65, true).name));
}

#[test]
fn bounded_titles_preserve_identity_across_reused_track_paths() {
    use crate::Transport;
    let prefix = "a".repeat(1024);
    let first = format!("{prefix}a");
    let other = format!("{prefix}b");
    for (old, next) in [
        (&first, &prefix),
        (&prefix, &first),
        (&first, &other),
        (&first, &first),
    ] {
        let mut player = recording();
        player.playback = Playback::Paused;
        player.update(&Value::dict_sv([metadata(old, 120_000_000)]), None);
        player.seek(60_000_000);
        let pending = Transport::SetPosition(player.seek_target().unwrap(), 10);
        let changed = player.update(&Value::dict_sv([metadata(next, 120_000_000)]), None);
        assert_eq!(changed, old != next);
        assert_eq!(player.title, prefix);
        assert_eq!(
            player.current_position_us(),
            if changed { 0 } else { 60_000_000 }
        );
        assert_eq!(player.command(pending).is_some(), !changed);
    }
}

#[test]
fn submissions_distinguish_new_feedback_from_repeated_reads() {
    let mut player = Player::new("test".into(), ":1.2".into());
    let sent = Player::position_stamp();
    assert!(player.position_sample().0 < sent);
    player.seek(42);
    let (sampled, value) = player.position_sample();
    assert!(sampled > sent);
    assert_eq!(value, 42);
    assert_eq!(player.position_sample(), (sampled, value));
    let sent = Player::position_stamp();
    player.update(&Value::dict_sv([("Position".into(), Value::I64(42))]), None);
    assert!(player.position_sample().0 > sent);
}
