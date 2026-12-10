//! Shortcut parsing with diagnostics that point at the offending part.

use super::*;

/// Key names suggested for an unknown key, before `F1` to `F24`.
const NAMED_KEYS: [&str; 12] = [
    "Return",
    "Enter",
    "Space",
    "Tab",
    "Escape",
    "Esc",
    "Backspace",
    "Up",
    "Down",
    "Left",
    "Right",
    "Print",
];

/// Highest function key number accepted in shortcuts.
const FUNCTION_KEY_COUNT: usize = 24;

use crate::keymap::MOD_NAMES as MODIFIER_NAMES;

/// Finds the `=` separating key and value.
/// In `keybinds`, a leading `=` or one after `+` is the `=` key itself, not the separator.
pub(super) fn equals_position(text: &str, in_keybinds: bool) -> Option<usize> {
    let key_end = if in_keybinds {
        text.find('=')
            .filter(|&index| index == 0 || text[..index].ends_with('+'))
            .map_or(0, |index| index + 1)
    } else {
        0
    };

    text[key_end..].find('=').map(|index| index + key_end)
}

pub(super) fn combo(word: Word, modifier: crate::keymap::Mods) -> Result<Combo, Diagnostic> {
    Combo::parse(word.text, modifier).ok_or_else(|| combo_error(word, modifier))
}

/// Explains why `word` is not a shortcut, checking its `+`-separated parts left to right.
fn combo_error(word: Word, modifier: crate::keymap::Mods) -> Diagnostic {
    let mut parts = word.text.split('+').peekable();
    let mut seen_modifiers = BTreeSet::new();

    while let Some(part) = parts.next() {
        let is_key = parts.peek().is_none();

        if is_key {
            return unknown_key(word.part(part));
        }

        if !seen_modifiers.insert(canonical_modifier(part, modifier)) {
            return word.part(part).problem(DUP_MOD);
        }

        let known = MODIFIER_NAMES
            .iter()
            .any(|name| name.eq_ignore_ascii_case(part));
        if !known {
            return word.part(part).unknown(MODIFIER, &MODIFIER_NAMES);
        }
    }

    unreachable!("split always includes a final key")
}

/// Lowercase modifier name with `mod` resolved, so `Mod+Super` counts as a repeat.
fn canonical_modifier(part: &str, modifier: crate::keymap::Mods) -> String {
    let name = part.to_ascii_lowercase();

    if name != "mod" {
        return name;
    }

    let resolved = if modifier == crate::keymap::Mods::ALT {
        "alt"
    } else {
        "super"
    };

    resolved.into()
}

fn unknown_key(key: Word) -> Diagnostic {
    let function_keys = (1..=FUNCTION_KEY_COUNT).map(|number| format!("F{number}"));
    let names: Vec<String> = NAMED_KEYS
        .into_iter()
        .map(String::from)
        .chain(function_keys)
        .collect();
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();

    let mut diagnostic = key.unknown(KEY, &name_refs);
    diagnostic.expected = KEY_NAME.into();

    diagnostic
}
