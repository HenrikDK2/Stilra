//! App blocks: per-app placement, autostart, effects, and passed shortcuts.

use super::super::super::{Direct, app::Overrides};
use super::*;
use std::time::Duration;

/// Units accepted for an app's start delay.
const DELAY_UNITS: [(&str, u64); 3] = [
    ("ms", NANOS_PER_MILLISECOND),
    ("s", NANOS_PER_SECOND),
    ("m", NANOS_PER_MINUTE),
];

impl Block<'_> {
    /// Validates an app entry and records `global-keys` and `exclusive-keys` shortcuts.
    pub(super) fn app_entry(
        &self,
        key: Word<'_>,
        value: Word<'_>,
        config: &mut Config,
        modifier: u32,
        errors: &mut Vec<Diagnostic>,
    ) {
        if !APP.contains(&key.text) {
            errors.push(key.unknown(SETTING, APP));
            return;
        }

        if !matches!(key.text, "global-keys" | "exclusive-keys") {
            return;
        }

        for item in value.text.split(',') {
            match combo(value.part(item.trim()), modifier) {
                Ok(combo) => config.keys.pass.push(PassRule {
                    combo,
                    exclusive: key.text == "exclusive-keys",
                    pattern: self.label.text.into(),
                }),
                Err(diagnostic) => errors.push(diagnostic),
            }
        }
    }

    pub(super) fn finish_app(
        self,
        effects: Overrides,
        config: &mut Config,
        errors: &mut Vec<Diagnostic>,
    ) {
        let mut app = App {
            effects,
            pattern: self.label.text.into(),
            ..Default::default()
        };

        for (key, value) in self.fields {
            apply_app_setting(&mut app, key, value, errors);
        }

        config.apps.push(app);
    }
}

fn apply_app_setting(app: &mut App, key: &str, value: Word, errors: &mut Vec<Diagnostic>) {
    match key {
        "start" => match command_words(value.text) {
            Ok(words) => app.start = Some(words),
            Err(message) => errors.push(value.error(message, COMMAND_EXPECTED)),
        },
        "delay" => match duration_nanos(value.text, &DELAY_UNITS) {
            Some(nanos) => app.delay = Duration::from_nanos(nanos),
            None => errors.push(value.error("Enter a duration with its unit.", "500ms, 5s or 2m")),
        },
        "workspace" => match workspace_index(value.text) {
            Some(index) => app.workspace = Some(index),
            None => errors.push(value.problem(WORKSPACE)),
        },
        "floating" => app.floating |= is_yes(value, "a floating setting", errors),
        "silent" => app.silent |= is_yes(value, "a silent setting", errors),
        "share-direct" => app.share_direct = direct(value, errors),
        _ => {}
    }
}

/// Reads `ask`, `allow` or `deny`; anything else is reported.
pub(super) fn direct(value: Word, errors: &mut Vec<Diagnostic>) -> Option<Direct> {
    let mode = Direct::parse(value.text);

    if mode.is_none() {
        errors.push(value.unknown("a direct capture mode", SCREENSHARE_DIRECT));
    }

    mode
}

/// Reads a `yes` or `no` value; anything else is reported and treated as `no`.
fn is_yes(value: Word, kind: &str, errors: &mut Vec<Diagnostic>) -> bool {
    match value.text {
        "yes" => true,
        "no" => false,
        _ => {
            errors.push(value.unknown(kind, &["yes", "no"]));
            false
        }
    }
}
