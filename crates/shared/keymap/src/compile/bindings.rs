//! Modifier map, interpret matching and virtual modifier resolution.
//!
//! Follows libxkbcommon: each key's real modifiers come from `modifier_map`;
//! interprets matched by keysym bind virtual modifiers and repeat to keys;
//! a virtual modifier maps to the union of the real modifiers of its keys,
//! unless the declaration gives an explicit mapping.

use crate::parse::mods::{REAL_MASK, REAL_MODIFIER_COUNT};
use crate::parse::{Interpret, KeyDef, ModMapTarget, Predicate, Source};
use std::collections::BTreeMap;

/// Per-key facts derived from the modifier map and interprets.
#[derive(Clone, Copy, Default)]
pub(super) struct KeyBinding {
    pub repeats: bool,
}

pub(super) struct Bindings {
    /// Resolved mapping for every modifier bit (real bits map to themselves).
    mapping: [u32; 32],

    /// Indexed like `Source::keys`.
    pub keys: Vec<KeyBinding>,
}

impl Bindings {
    /// Wl mask bits for a declared mask.
    pub fn effective(&self, declared: u32) -> u32 {
        (0..32)
            .filter(|bit| declared & (1 << bit) != 0)
            .fold(0, |mask, bit| mask | self.mapping[bit])
    }
}

/// `keys` maps XKB keycode -> index in `source.keys` (last definition wins).
pub(super) fn bind(source: &Source<'_>, keys: &BTreeMap<u32, usize>) -> Bindings {
    let modifier_map = modifier_map(source, keys);
    let mut bindings = vec![KeyBinding::default(); source.keys.len()];
    let mut virtual_mapping = [0u32; 32];

    for (keycode, &index) in keys {
        let key = &source.keys[index];
        let real = modifier_map.get(keycode).copied().unwrap_or(0);
        let (repeats, virtual_modifiers) = apply_interprets(&source.interprets, key, real);
        bindings[index].repeats = repeats;
        let virtual_modifiers = key.virtual_modifiers.unwrap_or(virtual_modifiers);

        for (bit, mapping) in virtual_mapping.iter_mut().enumerate() {
            if virtual_modifiers & (1 << bit) != 0 {
                *mapping |= real;
            }
        }
    }

    let mut mapping = [0u32; 32];

    for (bit, resolved) in mapping.iter_mut().enumerate() {
        *resolved = if bit < REAL_MODIFIER_COUNT {
            1 << bit
        } else {
            virtual_mapping[bit]
        };
    }

    for (index, modifier) in source.modifiers.virtuals.iter().enumerate() {
        if let Some(explicit) = modifier.explicit {
            mapping[REAL_MODIFIER_COUNT + index] = explicit;
        }
    }

    Bindings {
        mapping,
        keys: bindings,
    }
}

/// XKB keycode -> real modifier mask from `modifier_map` statements.
fn modifier_map(source: &Source<'_>, keys: &BTreeMap<u32, usize>) -> BTreeMap<u32, u32> {
    let mut map = BTreeMap::new();

    for entry in &source.modifier_map {
        let keycode = match entry.target {
            ModMapTarget::Key(name) => source.keycode(name),
            ModMapTarget::Keysym(keysym) => key_with_keysym(source, keys, keysym),
        };

        if let Some(keycode) = keycode {
            *map.entry(keycode).or_insert(0) |= 1 << entry.modifier;
        }
    }

    map
}

/// Lowest keycode whose first group produces `keysym`.
fn key_with_keysym(source: &Source<'_>, keys: &BTreeMap<u32, usize>, keysym: u32) -> Option<u32> {
    keys.iter()
        .find(|&(_, &index)| {
            source.keys[index]
                .groups
                .first()
                .is_some_and(|group| group.keysyms.contains(&keysym))
        })
        .map(|(&keycode, _)| keycode)
}

/// Returns (repeats, virtual modifiers) for a key with real modifiers `real`.
/// Keys with explicit actions take no interprets, like libxkbcommon.
fn apply_interprets(interprets: &[Interpret], key: &KeyDef<'_>, real: u32) -> (bool, u32) {
    let mut repeats = key.repeat;
    let mut virtual_modifiers = 0;

    if key.explicit_actions {
        return (repeats.unwrap_or(true), virtual_modifiers);
    }

    for (group_index, group) in key.groups.iter().enumerate() {
        for (level, &keysym) in group.keysyms.iter().enumerate() {
            let interpret = find_interpret(interprets, keysym, level, real);

            // The first level with a keysym decides repeat: its interpret's
            // flag, or repeat when no interpret matches.
            if keysym != 0 && repeats.is_none() {
                repeats = Some(interpret.is_none_or(|interpret| interpret.repeat));
            }

            let Some(interpret) = interpret else {
                continue;
            };

            let base = group_index == 0 && level == 0;

            if base || !interpret.level_one_only {
                virtual_modifiers |= interpret.virtual_modifier;
            }
        }
    }

    (repeats.unwrap_or(true), virtual_modifiers)
}

fn find_interpret(
    interprets: &[Interpret],
    keysym: u32,
    level: usize,
    real: u32,
) -> Option<&Interpret> {
    if keysym == 0 {
        return None;
    }

    interprets.iter().find(|interpret| {
        if interpret.keysym.is_some_and(|wanted| wanted != keysym) {
            return false;
        }

        let modifiers = if interpret.level_one_only && level != 0 {
            0
        } else {
            real
        };

        matches_predicate(interpret, modifiers & REAL_MASK)
    })
}

fn matches_predicate(interpret: &Interpret, modifiers: u32) -> bool {
    let wanted = interpret.modifiers;

    match interpret.predicate {
        Predicate::NoneOf => wanted & modifiers == 0,
        Predicate::AnyOfOrNone => modifiers == 0 || wanted & modifiers != 0,
        Predicate::AnyOf => wanted & modifiers != 0,
        Predicate::AllOf => wanted & modifiers == wanted,
        Predicate::Exactly => wanted == modifiers,
    }
}
