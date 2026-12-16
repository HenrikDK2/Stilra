//! Input blocks: pointer, touchpad and keyboard settings for matching devices.

use super::*;
use crate::config::InputRule;
use stilra_input::{Profile, ScrollMethod};

const SPEED: std::ops::RangeInclusive<f64> = -1.0..=1.0;
const REPEAT_RATE: std::ops::RangeInclusive<u32> = 1..=200;
const REPEAT_DELAY: std::ops::RangeInclusive<u32> = 50..=5000;

impl Block<'_> {
    pub(super) fn finish_input(self, config: &mut Config, errors: &mut Vec<Diagnostic>) {
        let mut rule = InputRule {
            pattern: self.label.text.to_ascii_lowercase(),
            ..Default::default()
        };

        for (key, value) in self.fields {
            apply_input_setting(&mut rule, key, value, errors);
        }

        config.input.push(rule);
    }

    pub(super) fn finish_gestures(self, config: &mut Config, errors: &mut Vec<Diagnostic>) {
        use crate::config::SwipeAction;

        const KEYS: [&str; 4] = [
            "swipe-3-left",
            "swipe-3-right",
            "swipe-4-left",
            "swipe-4-right",
        ];

        for (key, value) in self.fields {
            // perf-ok: small fixed list (const key table)
            let Some(index) = KEYS.iter().position(|name| *name == key) else {
                errors.push(value.error(format!("Unknown gesture {key}."), KEYS.join(", ")));
                continue;
            };

            let action = match value.text {
                "workspace" => Some(SwipeAction::Workspace),
                "client" => Some(SwipeAction::Client),
                "none" => Some(SwipeAction::Ignore),
                text => {
                    let words: Vec<_> = text.split_whitespace().collect();
                    crate::config::action(&words).map(SwipeAction::Run)
                }
            };

            if action.is_none() {
                errors.push(value.error(
                    "Unknown swipe action.",
                    "workspace, client, none or a keybinding action",
                ));
            }

            config.swipe_actions[index / 2][index % 2] = action;
        }
    }
}

fn yes_no(value: Word, kind: &str, errors: &mut Vec<Diagnostic>) -> Option<bool> {
    value
        .flag(kind, "yes", "no")
        .map_err(|problem| errors.push(problem))
        .ok()
}

fn number<T: std::str::FromStr + PartialOrd>(
    value: Word,
    range: &std::ops::RangeInclusive<T>,
    expected: &str,
    errors: &mut Vec<Diagnostic>,
) -> Option<T> {
    let parsed = value.text.parse::<T>().ok().filter(|n| range.contains(n));

    if parsed.is_none() {
        errors.push(value.error("Invalid number.", expected));
    }

    parsed
}

fn apply_input_setting(rule: &mut InputRule, key: &str, value: Word, errors: &mut Vec<Diagnostic>) {
    match key {
        "accel" => {
            let profiles = [("flat", Profile::Flat), ("adaptive", Profile::Adaptive)];

            rule.profile = value
                .choice("an acceleration profile", &profiles)
                .map_err(|problem| errors.push(problem))
                .ok();
        }
        "speed" => rule.speed = number(value, &SPEED, "-1 to 1", errors),
        "output" => rule.output = Some(value.text.to_owned()),
        "natural-scroll" => rule.natural_scroll = yes_no(value, "a scroll setting", errors),
        "tap" => rule.tap = yes_no(value, "a tap setting", errors),
        "tap-drag" => rule.tap_drag = yes_no(value, "a tap-drag setting", errors),
        "drag-lock" => rule.drag_lock = yes_no(value, "a drag lock setting", errors),
        "thumb-detection" => rule.thumb_detection = yes_no(value, "a thumb setting", errors),
        "click-method" => {
            rule.button_areas = value
                .choice(
                    "a click method",
                    &[("button-areas", true), ("clickfinger", false)],
                )
                .map_err(|problem| errors.push(problem))
                .ok();
        }
        "left-handed" => rule.left_handed = yes_no(value, "a handedness setting", errors),
        "disable-while-typing" => {
            rule.disable_while_typing = yes_no(value, "a typing setting", errors);
        }
        "scroll-method" => {
            let methods = [
                ("two-finger", ScrollMethod::TwoFinger),
                ("edge", ScrollMethod::Edge),
                ("on-button-down", ScrollMethod::OnButtonDown),
                ("none", ScrollMethod::None),
            ];

            rule.scroll_method = value
                .choice("a scroll method", &methods)
                .map_err(|problem| errors.push(problem))
                .ok();
        }
        "repeat-rate" => {
            rule.repeat_rate = number(value, &REPEAT_RATE, "1 to 200 keys per second", errors)
        }
        "repeat-delay" => {
            rule.repeat_delay = number(value, &REPEAT_DELAY, "50 to 5000 milliseconds", errors)
        }
        _ => {}
    }
}
