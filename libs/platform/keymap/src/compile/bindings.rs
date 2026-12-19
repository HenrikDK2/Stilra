//! Modifier map, interpret matching and virtual modifier resolution.
//!
//! Follows libxkbcommon: each key's real modifiers come from `modifier_map`;
//! interprets matched by keysym bind virtual modifiers and repeat to keys;
//! a virtual modifier maps to the union of the real modifiers of its keys,
//! unless the declaration gives an explicit mapping.

use crate::parse::mods::{REAL_MASK, REAL_MODIFIER_COUNT};
use crate::parse::{Interpret, KeyDef, ModMapTarget, Predicate, Source};
use std::collections::{BTreeMap, HashMap, HashSet};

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
    let mut interprets = InterpretIndex::new(&source.interprets);
    let mut bindings = vec![KeyBinding::default(); source.keys.len()];
    let mut virtual_mapping = [0u32; 32];

    for (keycode, &index) in keys {
        let key = &source.keys[index];
        let real = modifier_map.get(keycode).copied().unwrap_or(0);
        let (repeats, virtual_modifiers) = apply_interprets(&mut interprets, key, real);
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
    let has_keysym_targets = source
        .modifier_map
        .iter()
        .any(|entry| matches!(entry.target, ModMapTarget::Keysym(_)));
    let keysym_index = has_keysym_targets.then(|| build_keysym_index(source, keys));

    for entry in &source.modifier_map {
        let keycode = match entry.target {
            ModMapTarget::Key(name) => source.keycode(name),
            ModMapTarget::Keysym(keysym) => keysym_index
                .as_ref()
                .and_then(|index| index.get(&keysym).copied()),
        };

        if let Some(keycode) = keycode {
            *map.entry(keycode).or_insert(0) |= 1 << entry.modifier;
        }
    }

    map
}

/// Lowest keycode whose first group produces each keysym.
fn build_keysym_index(source: &Source<'_>, keys: &BTreeMap<u32, usize>) -> HashMap<u32, u32> {
    let mut index = HashMap::new();

    for (&keycode, &key_index) in keys {
        if let Some(group) = source.keys[key_index].groups.first() {
            for &keysym in &group.keysyms {
                index.entry(keysym).or_insert(keycode);
            }
        }
    }

    index
}

struct InterpretIndex<'a> {
    interprets: &'a [Interpret],
    by_keysym: HashMap<u32, Vec<usize>>,
    wildcards: Vec<usize>,
    cache: HashMap<(u32, bool, u8), Option<usize>>,
    wildcard_cache: HashMap<(bool, u8), Option<usize>>,
}

impl<'a> InterpretIndex<'a> {
    fn new(interprets: &'a [Interpret]) -> Self {
        let mut by_keysym: HashMap<u32, Vec<usize>> = HashMap::new();
        let mut wildcards = Vec::new();
        let mut seen = HashSet::new();

        for (index, interpret) in interprets.iter().enumerate() {
            // AllOf/Exactly with bits outside REAL_MASK can never match `modifiers & REAL_MASK`.
            if matches!(interpret.predicate, Predicate::AllOf | Predicate::Exactly)
                && interpret.modifiers & !REAL_MASK != 0
            {
                continue;
            }

            let signature = (
                interpret.keysym,
                interpret.predicate,
                (interpret.modifiers & REAL_MASK) as u8,
                interpret.level_one_only,
            );
            if !seen.insert(signature) {
                continue;
            }

            match interpret.keysym {
                Some(keysym) => by_keysym.entry(keysym).or_default().push(index),
                None => wildcards.push(index),
            }
        }

        Self {
            interprets,
            by_keysym,
            wildcards,
            cache: HashMap::new(),
            wildcard_cache: HashMap::new(),
        }
    }

    fn find(&mut self, keysym: u32, level: usize, real: u32) -> Option<&'a Interpret> {
        if keysym == 0 {
            return None;
        }

        let is_level_zero = level == 0;
        let real_mask = (real & REAL_MASK) as u8;
        let cache_key = (keysym, is_level_zero, real_mask);

        if let Some(&cached) = self.cache.get(&cache_key) {
            return cached.map(|index| &self.interprets[index]);
        }

        let wildcard = *self
            .wildcard_cache
            .entry((is_level_zero, real_mask))
            .or_insert_with(|| {
                first_matching(self.interprets, &self.wildcards, is_level_zero, real_mask)
            });

        let specific = self
            .by_keysym
            .get(&keysym)
            .and_then(|indices| first_matching(self.interprets, indices, is_level_zero, real_mask));

        let best = match (specific, wildcard) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };

        self.cache.insert(cache_key, best);
        best.map(|index| &self.interprets[index])
    }
}

fn first_matching(
    interprets: &[Interpret],
    indices: &[usize],
    is_level_zero: bool,
    real_mask: u8,
) -> Option<usize> {
    let real = u32::from(real_mask);

    indices.iter().copied().find(|&index| {
        let interpret = &interprets[index];
        let modifiers = if interpret.level_one_only && !is_level_zero {
            0
        } else {
            real
        };

        matches_predicate(interpret, modifiers)
    })
}

/// Returns (repeats, virtual modifiers) for a key with real modifiers `real`.
/// Keys with explicit actions take no interprets, like libxkbcommon.
fn apply_interprets(
    interprets: &mut InterpretIndex<'_>,
    key: &KeyDef<'_>,
    real: u32,
) -> (bool, u32) {
    let mut repeats = key.repeat;
    let mut virtual_modifiers = 0;

    if key.explicit_actions {
        return (repeats.unwrap_or(true), virtual_modifiers);
    }

    for (group_index, group) in key.groups.iter().enumerate() {
        for (level, &keysym) in group.keysyms.iter().enumerate() {
            let interpret = interprets.find(keysym, level, real);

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
