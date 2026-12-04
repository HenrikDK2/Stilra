//! Key types resolved to wl mask bits, and automatic type selection.

use super::bindings::Bindings;
use crate::parse::Source;
use crate::{KeyType, TypeEntry, keysym};
use std::collections::HashMap;

/// Index of the built-in one-level type used when a named type is missing.
pub(super) const FALLBACK: u16 = 0;

pub(super) struct TypeTable<'a> {
    pub types: Vec<KeyType>,
    pub entries: Vec<TypeEntry>,
    pub by_name: HashMap<&'a str, u16>,
}

impl<'a> TypeTable<'a> {
    pub fn new(source: &Source<'a>, bindings: &Bindings) -> Self {
        let fallback = KeyType {
            mask: 0,
            first_entry: 0,
            entry_count: 0,
            level_count: 1,
        };

        let mut table = Self {
            types: vec![fallback],
            entries: Vec::new(),
            by_name: HashMap::new(),
        };

        for definition in source.types.iter().take(usize::from(u16::MAX) - 1) {
            let first_entry = table.entries.len() as u32;

            for entry in &definition.entries {
                let modifiers = bindings.effective(entry.modifiers);

                // An entry naming only unbound virtual modifiers never matches.
                if entry.modifiers != 0 && modifiers == 0 {
                    continue;
                }

                table.entries.push(TypeEntry {
                    modifiers,
                    level: entry.level.min(u32::from(u16::MAX)) as u16,
                    preserve: bindings.effective(entry.preserve),
                });
            }

            let index = table.types.len() as u16;

            table.types.push(KeyType {
                mask: bindings.effective(definition.modifiers),
                first_entry,
                entry_count: table.entries.len() as u32 - first_entry,
                level_count: definition.level_count.min(u32::from(u16::MAX)) as u16,
            });

            table.by_name.insert(definition.name, index);
        }

        table
    }
}

/// Type for a group without an explicit one, chosen from its keysyms like
/// libxkbcommon (compiled keymaps omit types that this rule reproduces).
pub(super) fn automatic(keysyms: &[u32]) -> &'static str {
    let at = |level: usize| keysyms.get(level).copied().unwrap_or(0);
    let alphabetic = |lower: u32, upper: u32| keysym::is_lower(lower) && keysym::is_upper(upper);

    match keysyms.len() {
        0 | 1 => "ONE_LEVEL",
        2 if alphabetic(at(0), at(1)) => "ALPHABETIC",
        2 if keysym::is_keypad(at(0)) || keysym::is_keypad(at(1)) => "KEYPAD",
        2 => "TWO_LEVEL",
        3 | 4 if alphabetic(at(0), at(1)) && alphabetic(at(2), at(3)) => "FOUR_LEVEL_ALPHABETIC",
        3 | 4 if alphabetic(at(0), at(1)) => "FOUR_LEVEL_SEMIALPHABETIC",
        3 | 4 if keysym::is_keypad(at(0)) || keysym::is_keypad(at(1)) => "FOUR_LEVEL_KEYPAD",
        3 | 4 => "FOUR_LEVEL",
        _ => "EIGHT_LEVEL",
    }
}
