use super::*;

#[test]
fn repeated_seeks_use_the_pending_target_until_feedback_or_timeout() {
    let mut state = MediaState {
        position: 20 * SECOND,
        ..MediaState::default()
    };
    let now = Instant::now();
    let step = SliderKey::Step(5);
    assert_eq!(state.seek(step, 60 * SECOND, now), 25 * SECOND);
    state.observe(20 * SECOND, (now, 20 * SECOND));
    assert_eq!(state.seek(step, 60 * SECOND, now), 30 * SECOND);
    state.observe(25 * SECOND, (now + Duration::from_micros(1), 25 * SECOND));
    assert_eq!(
        state.seek(step, 60 * SECOND, now + Duration::from_micros(2)),
        35 * SECOND
    );
    state.observe(28 * SECOND, (now + Duration::from_millis(1), 28 * SECOND));
    assert_eq!(
        state.seek(step, 60 * SECOND, now + Duration::from_millis(2)),
        33 * SECOND
    );
    assert_eq!(
        state.seek(step, 60 * SECOND, now + Duration::from_secs(5)),
        33 * SECOND
    );
    state.position = i64::MAX;
    state.pending = None;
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
