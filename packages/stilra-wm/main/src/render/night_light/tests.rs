//! Test local clock jumps without changing the system or session clock.

use super::fade::Fade;
use super::*;
use wm_core::config::{Config, Moment};
use wm_core::keymap::Mods;

fn new_york() -> TimeZone {
    TimeZone::parse(include_bytes!(
        "../../../../../../libs/platform/time/tests/zones/New_York"
    ))
    .unwrap()
}

fn evening(until: &str) -> NightLight {
    let source = format!(
        "output {{\n night-temperature = 3400\n night-from = 21:00\n night-to = {until}\n latitude = 40.71\n longitude = -74\n}}\n"
    );

    Config::parse(&source, Mods::SUPER)
        .unwrap()
        .color
        .night
        .unwrap()
}

#[stilra_unit::test]
fn spring_clock_jump_does_not_delay_seven_am_switch() {
    let zone = new_york();
    let night = evening("07:00");
    let start = 1_772_935_200; // 2026-03-07 at 21:00 EST
    let jump = start + 5 * 3600;
    let end = jump + 4 * 3600;
    assert_eq!(zone.local_time(end).hour, 7);
    assert_eq!(phase_at(&night, start, &zone).next_change, Some(5 * 3600));
    assert_eq!(phase_at(&night, jump, &zone).next_change, Some(4 * 3600));
    assert!(!phase_at(&night, end, &zone).on);
}

#[stilra_unit::test]
fn fall_clock_jump_reenters_night_before_repeated_end() {
    let night = evening("01:30");
    let zone = new_york();
    let first = 1_793_511_000; // 2026-11-01 at 01:30 EDT
    let phase = phase_at(&night, first, &zone);
    assert!(!phase.on);
    assert_eq!(phase.next_change, Some(1800));
    assert!(phase_at(&night, first + 1800, &zone).on);
    assert!(!phase_at(&night, first + 3600, &zone).on);
}

#[stilra_unit::test]
fn solar_schedule_refreshes_once_at_midnight() {
    let zone = new_york();
    let mut night = evening("sunrise");
    let start = 1_772_935_200 - 86400;
    let midnight = start + 3 * 3600;
    assert_eq!(phase_at(&night, start, &zone).next_change, Some(3 * 3600));
    let after = phase_at(&night, midnight, &zone);
    assert!(after.on);
    let seconds = after.next_change.unwrap();
    assert!((6 * 3600..7 * 3600).contains(&seconds));
    assert!(!phase_at(&night, midnight + seconds as i64, &zone).on);

    night.schedule = Some((Moment::Clock(75600), Moment::Clock(25200)));
    assert_eq!(phase_at(&night, start, &zone).next_change, Some(10 * 3600));
    night.schedule = None;
    assert_eq!(phase_at(&night, start, &zone).next_change, None);
}

const MINUTE_NS: u64 = 60_000_000_000;

fn down() -> Fade {
    // 6500 K to 3400 K over 30 minutes: 62 steps of 25 K.
    Fade {
        from: 6500.,
        start_ns: 1_000,
        duration_ns: 30 * MINUTE_NS,
    }
}

#[stilra_unit::test]
fn fade_wakes_at_step_boundaries_not_every_frame() {
    let (fade, target) = (down(), 3400.);
    let mut now = fade.start_ns;
    let mut wakes = 0;
    let mut last = 6500.;

    while now < fade.start_ns + fade.duration_ns {
        let next = fade.next_ns(target, now);
        assert!(next > now, "deadline must move forward");
        now = next;
        wakes += 1;
        let shown = fade.shown(target, now);
        assert!(shown <= last, "monotonic toward the target");
        assert!(last - shown <= 25., "never skips a step");
        last = shown;
    }

    // One wake per 25 K step (plus the end), not ~108000 vblanks at 60 Hz.
    assert!((120..=130).contains(&wakes), "{wakes}");
    assert_eq!(last, 3400.);
}

#[stilra_unit::test]
fn fade_deadline_changes_the_shown_step() {
    let (fade, target) = (down(), 3400.);
    let now = fade.start_ns + 5 * MINUTE_NS;
    let before = fade.shown(target, now);
    let next = fade.next_ns(target, now);

    assert_ne!(fade.shown(target, next), before);
    assert_eq!(fade.shown(target, next - 2_000_000), before);
}

#[stilra_unit::test]
fn night_fade_requests_no_frames() {
    let (harness, _client) = crate::testing::pass::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    state.render.night.target = 3400.;
    state.render.night.fade = Some(down());

    assert!(state.render.night.fading());
    assert!(!state.pending_callbacks());
    assert!(!state.any_animation_active());

    let now = down().start_ns + 10 * MINUTE_NS;
    state.advance_night(now);
    assert_eq!(state.render.night.kelvin, down().shown(3400., now));
    assert!(!state.dirty.is_empty(), "a step damages the screen");
}

#[stilra_unit::test]
fn neutral_night_light_leaves_no_sdr_stage() {
    let (harness, _client) = crate::testing::pass::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let mut tuning = state
        .render
        .sdr_source
        .take()
        .map_or_else(Default::default, |s| s.0);
    tuning.night = Some(evening("07:00"));

    crate::render::sdr_output::configure(&mut state, &tuning);
    assert!(state.render.sdr_output.is_none(), "configured but neutral");

    state.set_night_kelvin(3400.);
    assert!(
        state.render.sdr_output.is_some(),
        "night light shows a tint"
    );

    state.set_night_kelvin(NEUTRAL_KELVIN);
    assert!(
        state.render.sdr_output.is_none(),
        "back to neutral drops the stage"
    );
    assert!(!state.dirty.is_empty());
}
