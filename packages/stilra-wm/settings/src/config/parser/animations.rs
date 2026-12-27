//! `animations` block and top-level `animations = on|off`.

use super::super::animations::{Animations, Curve, Motion, SPEED_RANGE};
use super::*;
use std::time::Duration;

const MOTION_EXPECTED: &str = "off, or a curve and duration such as ease-out 160ms";

impl Block<'_> {
    /// Reads an `animations` block over `animations`; missing settings keep their value.
    pub(super) fn animations(
        &self,
        mut animations: Animations,
        errors: &mut Vec<Diagnostic>,
    ) -> Animations {
        for (&key, &value) in &self.fields {
            match key {
                "enabled" => animations.enabled = flag(value, "yes", "no", errors),
                "speed" => animations.speed = speed(value, errors).unwrap_or(animations.speed),
                "open" => motion(value, &mut animations.open, errors),
                "close" => motion(value, &mut animations.close, errors),
                "retile" => motion(value, &mut animations.retile, errors),
                "workspace" => motion(value, &mut animations.workspace, errors),
                "focus" => motion(value, &mut animations.focus, errors),
                _ => {}
            }
        }

        animations
    }
}

/// Reads `off` or `<curve> <duration>` into `target`; a bad value is reported and ignored.
fn motion(value: Word<'_>, target: &mut Motion, errors: &mut Vec<Diagnostic>) {
    if value.text == "off" {
        target.duration = Duration::ZERO;
        return;
    }

    let mut words = value.text.split_whitespace();
    let curve_text = words.next().unwrap_or_default();

    let Some(curve) = Curve::from_name(curve_text) else {
        errors.push(
            value
                .part(curve_text)
                .unknown("an animation curve", Curve::NAMES),
        );
        return;
    };

    let (Some(duration_text), None) = (words.next(), words.next()) else {
        errors.push(value.error("Enter a curve and a duration.", MOTION_EXPECTED));
        return;
    };

    let rule = DurationRule::new(Units::SHORT).label("animation duration");

    match value.part(duration_text).duration(&rule) {
        Ok(duration) => *target = Motion { curve, duration },
        Err(problem) => errors.push(problem),
    }
}

/// Reads a flag; anything else is reported and treated as enabled.
fn flag(value: Word, on: &str, off: &str, errors: &mut Vec<Diagnostic>) -> bool {
    value
        .flag("an animations setting", on, off)
        .unwrap_or_else(|problem| {
            errors.push(problem);
            true
        })
}

/// Reads a speed multiplier inside `SPEED_RANGE`.
fn speed(value: Word, errors: &mut Vec<Diagnostic>) -> Option<f32> {
    let speed = value
        .text
        .parse::<f32>()
        .ok()
        .filter(|speed| SPEED_RANGE.contains(speed));

    if speed.is_none() {
        errors.push(value.error("Enter an animation speed.", "a number from 0.1 to 10"));
    }

    speed
}

impl Parser<'_> {
    /// Top-level visual settings after the generic ones: `focus-indicator` and
    /// `focus-indicator-style`; any other name is unknown.
    pub(super) fn visual_setting(&mut self, key: Word<'_>, value: Word<'_>) {
        use crate::config::{IndicatorMode, IndicatorStyle};
        let indicator = &mut self.config.focus_indicator;

        match key.text {
            "focus-indicator" => match IndicatorMode::parse(value.text) {
                Some(mode) => indicator.mode = mode,
                None => self
                    .errors
                    .push(value.error("Enter a focus indicator mode.", "context, always or off")),
            },
            "focus-indicator-style" => match IndicatorStyle::parse(value.text) {
                Some(style) => indicator.style = style,
                None => self
                    .errors
                    .push(value.error("Enter a focus indicator style.", "outline or handle")),
            },
            "profile-session-max" => match value.text.parse::<u32>() {
                Ok(mib) if (16..=1 << 20).contains(&mib) => {
                    self.config.profile_session_max_mib = Some(mib);
                }
                _ => self.errors.push(value.error(
                    "Enter a profile session size.",
                    "megabytes of disk, 16 to 1048576",
                )),
            },
            removed if REMOVED_TOP.contains(&removed) => {}
            _ => self.errors.push(key.unknown(SETTING, TOP)),
        }
    }

    /// Handles top-level `animations = on|off`, a shorthand for `enabled`.
    pub(super) fn animations_switch(&mut self, value: Word<'_>) {
        self.config.animations.enabled = flag(value, "on", "off", &mut self.errors);
    }
}
