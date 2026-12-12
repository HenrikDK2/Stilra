//! Test local clock jumps without changing the system or session clock.

use super::*;
use wm_core::config::{Config, Moment};
use wm_core::keymap::Mods;

fn new_york() -> TimeZone {
    TimeZone::parse(include_bytes!(
        "../../../../../libs/platform/time/tests/zones/New_York"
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

#[test]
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

#[test]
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

#[test]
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
