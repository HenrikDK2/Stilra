//! Compiles parsed definitions into the flat lookup tables of [`Keymap`].

mod bindings;
mod key_type;

use crate::parse::{GroupDef, KeyDef, Source};
use crate::{EVDEV_OFFSET, Group, Key, Keymap, Level, Modifier, keysym};
use bindings::Bindings;
use key_type::TypeTable;
use std::collections::BTreeMap;

pub(crate) fn compile(source: &Source<'_>) -> Keymap {
    let keys_by_code = keys_by_keycode(source);
    let bindings = bindings::bind(source, &keys_by_code);
    let types = TypeTable::new(source, &bindings);

    let mut keymap = Keymap {
        keys: Vec::new(),
        groups: Vec::new(),
        levels: Vec::new(),
        types: types.types,
        entries: types.entries,
        modifier_masks: modifier_masks(source, &bindings),
    };

    let highest = keys_by_code.keys().next_back().copied().unwrap_or(0);
    let length = highest.saturating_sub(EVDEV_OFFSET) as usize + 1;
    keymap.keys.resize(length, Key::default());

    for (&keycode, &index) in &keys_by_code {
        let Some(evdev) = keycode.checked_sub(EVDEV_OFFSET) else {
            continue;
        };

        let definition = &source.keys[index];
        let mut key = add_groups(&mut keymap, &types.by_name, definition);
        key.repeats = bindings.keys[index].repeats;
        keymap.keys[evdev as usize] = key;
    }

    keymap
}

/// Highest XKB keycode kept. Evdev codes end at KEY_MAX (0x2ff); the margin
/// allows growth while bounding the key table for hostile keymaps.
const MAX_KEYCODE: u32 = 0xfff;

/// XKB keycode -> index of the key's last definition in `source.keys`.
fn keys_by_keycode(source: &Source<'_>) -> BTreeMap<u32, usize> {
    let mut keys = BTreeMap::new();

    for (index, key) in source.keys.iter().enumerate() {
        let keycode = source
            .keycode(key.name)
            .filter(|&keycode| keycode <= MAX_KEYCODE);

        if let Some(keycode) = keycode {
            keys.insert(keycode, index);
        }
    }

    keys
}

/// Appends a key's groups and levels; returns the key without its repeat flag.
fn add_groups(
    keymap: &mut Keymap,
    types: &std::collections::HashMap<&str, u16>,
    definition: &KeyDef<'_>,
) -> Key {
    let group_count = definition.groups.len().min(usize::from(u8::MAX));

    let key = Key {
        first_group: keymap.groups.len() as u32,
        group_count: group_count as u8,
        group_mode: definition.group_mode,
        repeats: false,
    };

    for group in &definition.groups[..group_count] {
        let type_name = group
            .type_name
            .or(definition.default_type)
            .unwrap_or_else(|| key_type::automatic(&group.keysyms));

        let key_type = types.get(type_name).copied().unwrap_or(key_type::FALLBACK);
        add_group(keymap, key_type, group);
    }

    key
}

fn add_group(keymap: &mut Keymap, key_type: u16, group: &GroupDef<'_>) {
    let type_levels = keymap.types[usize::from(key_type)].level_count;
    let level_count = group.keysyms.len().min(usize::from(type_levels));

    keymap.groups.push(Group {
        key_type,
        level_count: level_count as u16,
        first_level: keymap.levels.len() as u32,
    });

    for &keysym in &group.keysyms[..level_count] {
        let caps_keysym = keysym::to_upper(keysym);

        keymap.levels.push(Level {
            keysym,
            caps_keysym,
            text: keysym::to_char(keysym),
            caps_text: keysym::to_char(caps_keysym),
        });
    }
}

fn modifier_masks(source: &Source<'_>, bindings: &Bindings) -> [u32; Modifier::COUNT] {
    Modifier::ALL.map(|modifier| {
        let (name, real_index) = modifier.source();

        let mask = source
            .modifiers
            .bit(name)
            .map(|declared| bindings.effective(declared))
            .unwrap_or(0);

        if mask == 0 { 1 << real_index } else { mask }
    })
}
