//! Keybinds blocks: shortcuts mapped to actions, kept only when they differ from the defaults.

use super::*;
use crate::{
    action::Action,
    keymap::{self, Mods},
};

/// Actions take at most two words; a third word is kept to point at it in diagnostics.
const MAX_ACTION_WORDS: usize = 3;

impl Block<'_> {
    pub(super) fn keybind_entry(
        &mut self,
        key: Word<'_>,
        value: Word<'_>,
        config: &mut Config,
        modifier: crate::keymap::Mods,
        errors: &mut Vec<Diagnostic>,
    ) {
        let combo = combo(key, modifier)
            .map_err(|diagnostic| errors.push(diagnostic))
            .ok();
        let action = match spawn_command(value.text) {
            Some(command) => spawn_action(value, command, &mut config.keys),
            None => binding_action(value),
        };

        if let Some(combo) = combo
            && !self.seen_keys.insert(combo)
        {
            errors.push(key.problem(DUP_BIND));
        }

        match action {
            Ok(action) => {
                if let Some(combo) = combo {
                    // Plain Shift+Tab has a default only while moving a window.
                    let drag_tab = combo.key == keymap::KEY_TAB && combo.modifiers == Mods::SHIFT;
                    if !drag_tab && keymap::lookup(modifier, combo.modifiers, combo.key) == action {
                        config.keys.overrides.remove(&combo);
                    } else {
                        config.keys.overrides.insert(combo, action);
                    }
                }
            }
            Err(diagnostic) => errors.push(diagnostic),
        }
    }
}

/// Returns the command line of a `spawn <command>` value.
fn spawn_command(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("spawn")?;
    let ends_word = rest.is_empty() || rest.starts_with(char::is_whitespace);

    ends_word.then(|| rest.trim())
}

/// Checks a spawn command line and returns the action running it.
fn spawn_action(
    value: Word,
    command: &str,
    keys: &mut crate::config::Keys,
) -> Result<Option<Action>, Diagnostic> {
    match command_words(command) {
        Ok(words) if !words.is_empty() => Ok(Some(Action::Spawn(keys.spawn_index(command)))),
        Ok(_) => Err(value.error(SPAWN_COMMAND, COMMAND_EXPECTED)),
        Err(message) => Err(value.error(message, COMMAND_EXPECTED)),
    }
}

/// Parses a binding value; `none` yields `None` to remove a default binding.
fn binding_action(value: Word) -> Result<Option<Action>, Diagnostic> {
    let mut storage = [""; MAX_ACTION_WORDS];
    let mut length = 0;

    for (index, word) in value
        .text
        .split_whitespace()
        .take(MAX_ACTION_WORDS)
        .enumerate()
    {
        storage[index] = word;
        length = index + 1;
    }

    let words = &storage[..length];

    if words == ["none"] {
        return Ok(None);
    }

    action(words)
        .map(Some)
        .ok_or_else(|| action_error(value, words))
}

/// Explains why `words`, the non-empty start of `value`, are not an action.
fn action_error(value: Word, words: &[&str]) -> Diagnostic {
    let operation = words[0];

    if !ACTIONS.contains(&operation) {
        return value.part(operation).unknown(ACTION, ACTIONS);
    }

    let takes_argument = matches!(
        operation,
        "focus" | "move" | "layout" | "workspace" | "send" | "share"
    );
    let length = 1 + usize::from(takes_argument);

    if let Some(extra) = words.get(length) {
        return value
            .part(extra)
            .error(EXTRA_ARGS, words[..length].join(" "));
    }

    let argument = value.part(words.get(1).copied().unwrap_or(operation));

    match operation {
        "focus" | "move" => argument.unknown(DIRECTION, &["left", "right", "up", "down"]),
        "layout" => argument.unknown(CYCLE, &["next", "prev"]),
        "workspace" | "send" => argument.problem(WORKSPACE),
        "share" => argument.unknown(SHARE, &["switch", "private", "stop"]),
        _ => argument.error(NO_ARGS, operation),
    }
}
