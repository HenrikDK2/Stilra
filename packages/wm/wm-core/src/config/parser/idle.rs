//! `idle` block: stage timeouts, battery multiplier and the fullscreen inhibit switch.

use super::super::idle::{BATTERY_RANGE, Idle};
use super::*;
use std::time::Duration;

impl Block<'_> {
    /// Reads an `idle` block over `idle`; missing settings keep their value.
    pub(super) fn idle(&self, mut idle: Idle, errors: &mut Vec<Diagnostic>) -> Idle {
        for (&key, &value) in &self.fields {
            match key {
                "dim" => stage(value, &mut idle.dim, errors),
                "lock" => stage(value, &mut idle.lock, errors),
                "screen-off" => stage(value, &mut idle.screen_off, errors),
                "suspend" => stage(value, &mut idle.suspend, errors),
                "on-battery" => battery(value, &mut idle.on_battery, errors),
                "inhibit-fullscreen" => match value.flag("an idle setting", "yes", "no") {
                    Ok(on) => idle.inhibit_fullscreen = on,
                    Err(problem) => errors.push(problem),
                },
                _ => {}
            }
        }

        idle
    }
}

/// Reads `off` or a duration into `target`; a bad value is reported and ignored.
fn stage(value: Word<'_>, target: &mut Option<Duration>, errors: &mut Vec<Diagnostic>) {
    if value.text == "off" {
        *target = None;
        return;
    }

    let rule = DurationRule::new(Units::LONG)
        .label("idle timeout")
        .positive();

    match value.duration(&rule) {
        Ok(duration) => *target = Some(duration),
        Err(problem) => errors.push(problem),
    }
}

/// Reads a percentage such as `50%` into a multiplier inside `BATTERY_RANGE`.
fn battery(value: Word<'_>, target: &mut f32, errors: &mut Vec<Diagnostic>) {
    let percent = value
        .text
        .strip_suffix('%')
        .and_then(|digits| digits.parse::<f32>().ok())
        .map(|percent| percent / 100.);

    match percent.filter(|factor| BATTERY_RANGE.contains(factor)) {
        Some(factor) => *target = factor,
        None => {
            errors.push(value.error("Enter a percentage from 10% to 100%.", "on-battery = 50%"))
        }
    }
}
