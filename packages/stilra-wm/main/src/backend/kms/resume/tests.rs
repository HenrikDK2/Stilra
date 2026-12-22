use super::{ModeUnavailable, Options, RETRY_NS, Wait, on_any_mode};

#[stilra_unit::test]
fn a_session_without_an_output_looks_for_one_every_second_and_on_a_uevent() {
    let mut wait = Wait::default();
    assert!(!wait.active());
    assert!(!wait.due(|| panic!("a session that shows frames reads no clock")));

    // A uevent for another connector does not start a search.
    wait.look_now();
    assert!(!wait.active());

    wait.put_off(5);
    assert!(wait.active());
    assert!(!wait.due(|| 4 + RETRY_NS));
    assert!(wait.due(|| 5 + RETRY_NS));

    wait.look_now();
    assert!(wait.due(|| 6));
    wait.put_off(6);
    assert!(!wait.due(|| 7), "a failed search waits again");
}

#[stilra_unit::test]
fn a_refused_first_frame_is_forgiven_until_the_display_shows_one() {
    let mut wait = Wait::default();
    assert!(!wait.returning(), "a refusal at startup ends the session");
    wait.put_off(1);
    wait.found();
    assert!(!wait.active() && wait.returning());

    // The driver refused it, so the search starts again.
    wait.refused(2);
    assert!(wait.active() && wait.returning());
    wait.found();
    wait.presented();
    assert!(!wait.active() && !wait.returning());
}

/// A driver that never takes the frame must not cost a modeset and a warning every second.
#[stilra_unit::test]
fn a_display_that_keeps_refusing_is_tried_ever_later_and_reported_once() {
    let mut wait = Wait::default();
    let (mut attempts, mut warnings) = (Vec::new(), 0);
    wait.put_off(0);

    while let Some(at) = wait.look_at.filter(|at| *at < 600 * RETRY_NS) {
        assert!(wait.due(|| at));
        wait.found();
        attempts.push(at / RETRY_NS);
        warnings += u32::from(wait.warn_level() == stilra_log::Level::Warn);
        wait.refused(at);
    }

    assert_eq!(attempts[..7], [1, 2, 4, 8, 16, 32, 62]);
    assert_eq!(attempts.len(), 24, "ten minutes: {attempts:?}");
    assert_eq!(warnings, 1);

    // A uevent is worth a look at once, and a missing display is looked for as before.
    wait.look_now();
    assert!(wait.due(|| 1));
    wait.put_off(5);
    assert!(wait.due(|| 5 + RETRY_NS));

    wait.found();
    wait.presented();
    assert_eq!(wait.warn_level(), stilra_log::Level::Warn);
    wait.refused(0);
    assert_eq!(wait.look_at, Some(RETRY_NS), "a shown frame starts over");
}

/// A still screen without a keyboard has no other wakeup than this timer.
#[stilra_unit::test]
fn every_wait_sets_the_timer_to_the_next_look() {
    let mut wait = Wait::default();
    assert_eq!(wait.rearm(), None, "nothing to wait for");

    wait.put_off_inputs(5);
    assert_eq!(wait.rearm(), Some(5 + RETRY_NS));
    assert_eq!(wait.rearm(), None, "it is set already");
    wait.put_off(3);
    assert_eq!(wait.rearm(), Some(3 + RETRY_NS), "the earlier look wins");

    // The look for an output fails; the one for inputs is next, and fails too.
    wait.put_off(3 + RETRY_NS);
    assert_eq!(wait.rearm(), Some(5 + RETRY_NS));
    assert!(!wait.take_inputs(|| 4 + RETRY_NS));
    assert!(wait.take_inputs(|| 5 + RETRY_NS));
    wait.put_off_inputs(5 + RETRY_NS);
    assert_eq!(wait.rearm(), Some(3 + 2 * RETRY_NS));

    // A uevent makes the look due at once, and both end with nothing left to wake for.
    wait.look_now();
    assert_eq!(wait.rearm(), Some(1));
    wait.found();
    assert!(wait.take_inputs(|| u64::MAX));
    assert_eq!(wait.rearm(), Some(0), "the timer stops");
    assert!(!wait.take_inputs(|| panic!("no clock without a wait")));
}

#[stilra_unit::test]
fn a_monitor_without_the_asked_mode_comes_up_in_its_own() {
    let mut options = Options::default();
    options.mode = Some("3840x2160@60".into());
    let mut tried = Vec::new();
    let found = on_any_mode(&mut options, |options| {
        tried.push(options.mode.clone());
        options
            .mode
            .is_none()
            .then_some(7)
            .ok_or(ModeUnavailable.into())
    });
    assert_eq!(found.unwrap(), 7);
    assert_eq!(tried, [Some("3840x2160@60".into()), None]);
    assert!(options.mode.is_some(), "the next monitor may have it");

    // Any other refusal waits for the next look.
    let mut calls = 0;
    let missing = on_any_mode(&mut options, |_| -> super::Result<()> {
        calls += 1;
        Err("no matching connected output".into())
    });
    assert!(missing.is_err());
    assert_eq!(calls, 1);
}
