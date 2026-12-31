use super::*;
use panel_dashboard::drawer::MediaState;
use panel_media::Player;
use panel_media::TrackId;
use stilra_ui::Rect;

#[test]
fn repeated_seeks_use_the_pending_target_until_feedback_or_timeout() {
    let mut state = MediaState::default();
    state.position = 20 * SECOND;
    let now = 10;
    let old_sample = Player::position_stamp();
    let step = SliderKey::Step(5);
    assert_eq!(state.seek(step, 60 * SECOND, now), 25 * SECOND);
    state.observe(20 * SECOND, (old_sample, 20 * SECOND));
    assert_eq!(state.seek(step, 60 * SECOND, now), 30 * SECOND);
    state.observe(25 * SECOND, (Player::position_stamp(), 25 * SECOND));
    assert_eq!(state.seek(step, 60 * SECOND, now + 2_000), 35 * SECOND);
    state.observe(28 * SECOND, (Player::position_stamp(), 28 * SECOND));
    assert_eq!(state.seek(step, 60 * SECOND, now + 2_000_000), 33 * SECOND);
    assert_eq!(
        state.seek(step, 60 * SECOND, now + 5_000_000_000),
        33 * SECOND
    );
    state.position = i64::MAX;
    state.clear_pending();
    assert_eq!(state.seek(step, i64::MAX, now), i64::MAX - 1);
}

#[test]
fn endpoints_and_invalid_rates_cannot_spin_the_panel() {
    for rate in [0., f64::NAN] {
        assert_eq!(next_tick(SECOND, 2 * SECOND, rate), None);
    }
    assert_eq!(next_tick(2 * SECOND, 2 * SECOND, 1.), None);
    assert_eq!(next_tick(0, 2 * SECOND, -1.), None);
    assert_eq!(next_tick(SECOND / 2, 2 * SECOND, 2.), Some(250_000_000));
    assert_eq!(
        next_tick(SECOND / 2, 2 * SECOND, f64::MAX),
        Some(50_000_000)
    );
}

#[test]
fn seek_position_handles_extreme_lengths_without_overflow() {
    let track = Rect::new(10, 0, 200, 4);
    assert_eq!(position(track, 110, i64::MAX), i64::MAX / 2);
    assert_eq!(position(track, 210, i64::MAX), i64::MAX - 1);
    assert_eq!(position(track, 110, 0), 0);
    assert_eq!(position(track, 110, -5), 0);
}

#[test]
fn same_tick_feedback_is_ordered_by_submission() {
    let mut state = MediaState::default();
    let old_sample = Player::position_stamp();
    state.submit(100, 10 * SECOND);
    state.observe(2 * SECOND, (old_sample, 2 * SECOND));
    assert_eq!(
        state.seek(SliderKey::Step(5), 60 * SECOND, 100),
        15 * SECOND
    );
    state.observe(4 * SECOND, (Player::position_stamp(), 4 * SECOND));
    assert_eq!(state.seek(SliderKey::Step(5), 60 * SECOND, 100), 9 * SECOND);
}

#[test]
fn pending_seek_expires_at_two_seconds_on_the_panel_clock() {
    let mut state = MediaState::default();
    state.submit(100, 10 * SECOND);
    let mut before = state;
    assert_eq!(
        before.seek(SliderKey::Step(5), 60 * SECOND, 2_000_000_099),
        15 * SECOND
    );
    assert_eq!(
        state.seek(SliderKey::Step(5), 60 * SECOND, 2_000_000_100),
        5 * SECOND
    );
    assert_eq!(state.queued_len(), 0);
}

#[test]
fn collapsed_track_drops_keyboard_focus() {
    let mut screen = panel_render::Screen::default();
    screen.drawer = Some(View::Dashboard);
    screen.drawer_input.focus.set(Some(MEDIA));
    let target = seekable_track();
    screen.tiles.media.length = Some(60 * SECOND);
    screen.tiles.media.target = Some(target);
    for height in [64, 63] {
        screen.logical.1 = (1..1200)
            .find(|h| {
                screen.logical.1 = *h;
                screen.drawer_layout().controls[MEDIA].height == height
            })
            .unwrap();
        screen.playback.focus = MediaFocus::Timeline;
        assert_eq!(screen.media_key(SliderKey::Step(5)), height == 64);
        assert_eq!(screen.playback.focus == MediaFocus::Timeline, height == 64);
        if height == 64 {
            assert!(matches!(screen.commands.pop(),
                    Some(Command::Transport(Transport::SetPosition(track, at)))
                    if track == target && at == 5 * SECOND));
        }

        assert!(screen.commands.is_empty());
    }
}

// TrackId is intentionally opaque. Obtain one from a real MPRIS snapshot.
fn seekable_track() -> TrackId {
    use std::os::fd::{AsFd, AsRawFd};
    use stilra_dbus::{Value, testing::TestBus};
    use stilra_sys::event::{Poll, Timer};
    let bus = TestBus::start().expect("MPRIS test requires a private D-Bus daemon");
    let mut player = bus.peer();
    let serial = player
        .bus
        .request_name("org.mpris.MediaPlayer2.Test", 0)
        .unwrap();
    player.reply(serial);

    let mut media = panel_media::Media::connect(Some(bus.address()), None);
    let poll = Poll::new().unwrap();
    let guard = Timer::registered(&poll, 2).unwrap();
    guard.set(3_000_000_000).unwrap();
    poll.watch(player.bus.as_fd(), 1).unwrap();
    let fd = media.fds().next().unwrap().fd;
    poll.watch(fd, 0).unwrap();
    let fd = fd.as_raw_fd();
    loop {
        match poll.wait().unwrap() {
            0 => {
                media.dispatch(fd);
                if let Some(player) = media.players().active() {
                    return player.seek_target().expect("seekable snapshot");
                }
            }
            1 => {
                for msg in player.bus.poll_read().unwrap() {
                    if msg.member.as_deref() == Some("GetAll") {
                        let props = Value::dict_sv([
                            ("CanSeek".into(), Value::Bool(true)),
                            ("CanControl".into(), Value::Bool(true)),
                            ("PlaybackStatus".into(), Value::String("Paused".into())),
                            (
                                "Metadata".into(),
                                Value::dict_sv([
                                    ("mpris:length".into(), Value::I64(60 * SECOND)),
                                    ("mpris:trackid".into(), Value::Path("/track/1".into())),
                                ]),
                            ),
                        ]);
                        player.bus.send(msg.reply(vec![props])).unwrap();
                    }
                }
            }
            _ => panic!("MPRIS snapshot timed out"),
        }
    }
}
