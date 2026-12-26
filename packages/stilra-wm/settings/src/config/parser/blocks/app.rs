//! App blocks: per-app placement, autostart, effects, and passed shortcuts.

use super::super::super::{
    Direct,
    app::{MAX_TILE_SLOTS, Overrides},
};

use super::*;

impl Block<'_> {
    /// Validates an app entry and records `global-keys` and `exclusive-keys` shortcuts.
    pub(super) fn app_entry(
        &self,
        key: Word<'_>,
        value: Word<'_>,
        config: &mut Config,
        modifier: crate::keymap::Mods,
        errors: &mut Vec<Diagnostic>,
    ) {
        if !APP.contains(&key.text) {
            errors.push(key.unknown("an app setting", APP));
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

        let tile_slot = self.fields.get("tile-slot").copied();

        for (key, value) in self.fields {
            apply_app_setting(&mut app, key, value, errors);
        }

        if let Some(value) = tile_slot
            && app.workspace.is_none()
        {
            errors.push(value.error(
                "A tile slot needs an explicit workspace.",
                "workspace = 1..10",
            ));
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
        "delay" => match value.duration(&DurationRule::new(Units::SHORT).label("start delay")) {
            Ok(delay) => app.delay = delay,
            Err(problem) => errors.push(problem),
        },
        "workspace" => match workspace_index(value.text) {
            Some(index) => app.workspace = Some(index),
            None => errors.push(value.problem(WORKSPACE)),
        },
        "tile-slot" => match value.text.parse::<u8>() {
            Ok(slot @ 1..=MAX_TILE_SLOTS) => app.tile_slot = Some(slot - 1),
            _ => errors.push(value.error("Invalid tile slot.", "a whole number from 1 to 32")),
        },
        "floating" => app.floating = Some(is_yes(value, "a floating setting", errors)),
        "side-button-keys" => {
            app.side_button_keys = Some(is_yes(value, "a side button setting", errors))
        }
        "silent" => app.silent |= is_yes(value, "a silent setting", errors),
        "share-direct" => app.share_direct = direct(value, errors),
        "panel-control" => app.panel_control = Some(permission(value, errors)),
        "virtual-input" => app.virtual_input = Some(permission(value, errors)),
        "clipboard-control" => app.clipboard_control = Some(permission(value, errors)),
        "input-method" => app.input_method = Some(permission(value, errors)),
        "share-dmabuf" => app.share_dmabuf = Some(is_yes(value, "a share-dmabuf setting", errors)),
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

/// Reads `allow` or `deny`; anything else is reported and treated as `deny`.
fn permission(value: Word, errors: &mut Vec<Diagnostic>) -> bool {
    match value.text {
        "allow" => true,
        "deny" => false,
        _ => {
            errors.push(value.unknown("a permission mode", &["allow", "deny"]));
            false
        }
    }
}

/// Reads a `yes` or `no` value; anything else is reported and treated as `no`.
fn is_yes(value: Word, kind: &str, errors: &mut Vec<Diagnostic>) -> bool {
    value.flag(kind, "yes", "no").unwrap_or_else(|problem| {
        errors.push(problem);
        false
    })
}
