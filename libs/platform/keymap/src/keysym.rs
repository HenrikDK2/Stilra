//! Keysym names, keysym -> Unicode and simple case mapping.
//!
//! `keysyms.txt` lists every libxkbcommon keysym name with its value and, when
//! the direct rule in [`to_char`] does not cover it, its code point.
//! Regenerate it with `stilra-tables keysyms`. The tables are built once per process on
//! first use (keymap parsing); key lookups never touch them.

use std::collections::HashMap;
use std::sync::OnceLock;

const TABLE: &str = include_str!("keysyms.txt");

/// Keysyms 0x01000000..=0x0110ffff encode the code point directly.
const UNICODE_OFFSET: u32 = 0x0100_0000;
const UNICODE_DIRECT_FIRST: u32 = 0x0100_0000;
const UNICODE_DIRECT_LAST: u32 = 0x0110_ffff;

const KEYPAD_FIRST: u32 = 0xff80;
const KEYPAD_LAST: u32 = 0xffbd;

struct Tables {
    by_name: HashMap<&'static str, u32>,

    /// Keysym -> code point, for keysyms outside the direct ranges.
    to_unicode: HashMap<u32, u32>,

    /// Code point -> lowest keysym that produces it, for the same keysyms.
    from_unicode: HashMap<u32, u32>,
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(build_tables)
}

fn build_tables() -> Tables {
    let mut tables = Tables {
        by_name: HashMap::with_capacity(TABLE.len() / 16),
        to_unicode: HashMap::new(),
        from_unicode: HashMap::new(),
    };

    for line in TABLE.lines() {
        let mut fields = line.split(' ');
        let name = fields.next().unwrap_or_default();
        let value = fields.next().and_then(hex);
        let code_point = fields.next().and_then(hex);

        let Some(value) = value else {
            continue;
        };

        tables.by_name.insert(name, value);

        if let Some(code_point) = code_point {
            tables.to_unicode.insert(value, code_point);
            let lowest = tables.from_unicode.entry(code_point).or_insert(value);
            *lowest = (*lowest).min(value);
        }
    }

    tables
}

fn hex(text: &str) -> Option<u32> {
    u32::from_str_radix(text, 16).ok()
}

/// Build the reverse table only for clients that need to name keys.
/// The first spelling in keysyms.txt wins when names are aliases.
pub(crate) fn name(keysym: u32) -> Option<&'static str> {
    static NAMES: OnceLock<HashMap<u32, &'static str>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        let mut names = HashMap::new();

        for (&name, &value) in &tables().by_name {
            names
                .entry(value)
                .and_modify(|first: &mut &'static str| *first = (*first).min(name))
                .or_insert(name);
        }

        names
    });

    names.get(&keysym).copied()
}

/// Keysym for a name: table names, `U20AC` and `0x1008ff13` forms.
pub(crate) fn from_name(name: &str) -> Option<u32> {
    if let Some(&value) = tables().by_name.get(name) {
        return Some(value);
    }

    if let Some(digits) = name.strip_prefix("0x") {
        return hex(digits);
    }

    // `Uxxxx`: Latin-1 code points are their own keysym, others use the
    // direct Unicode encoding (U20AC is 0x010020ac, not EuroSign).
    let code_point = name.strip_prefix('U').and_then(hex)?;

    if is_latin1_printable(code_point) {
        return Some(code_point);
    }

    char::from_u32(code_point)
        .filter(|character| !character.is_control() && code_point >= 0x100)
        .map(|_| code_point + UNICODE_OFFSET)
}

fn is_latin1_printable(value: u32) -> bool {
    (0x20..=0x7e).contains(&value) || (0xa0..=0xff).contains(&value)
}

/// Character a keysym types, as libxkbcommon's `xkb_keysym_to_utf32`.
/// Control keys yield their C0 code (Return is `'\r'`); dead keys yield none.
pub(crate) fn to_char(keysym: u32) -> Option<char> {
    if is_latin1_printable(keysym) {
        return char::from_u32(keysym);
    }

    if (UNICODE_DIRECT_FIRST..=UNICODE_DIRECT_LAST).contains(&keysym) {
        return char::from_u32(keysym - UNICODE_OFFSET);
    }

    tables()
        .to_unicode
        .get(&keysym)
        .and_then(|&code_point| char::from_u32(code_point))
}

/// Keysym for a character: Latin-1 directly, then a named keysym, then the
/// direct Unicode encoding.
pub(crate) fn from_char(character: char) -> u32 {
    let code_point = u32::from(character);

    if is_latin1_printable(code_point) {
        return code_point;
    }

    if let Some(&keysym) = tables().from_unicode.get(&code_point) {
        return keysym;
    }

    code_point + UNICODE_OFFSET
}

/// Simple (one-to-one) uppercase mapping of a character.
/// Like libxkbcommon, `ß` uppercases to `ẞ` (its full mapping is "SS").
/// Other characters whose full mapping has several characters stay unchanged.
pub(crate) fn upper_char(character: char) -> char {
    if character == 'ß' {
        return 'ẞ';
    }

    single(character.to_uppercase()).unwrap_or(character)
}

/// Simple (one-to-one) lowercase mapping of a character. `İ` is the only
/// character whose full mapping has several characters ("i" + U+0307);
/// its simple mapping is `i`.
fn lower_char(character: char) -> char {
    if character == 'İ' {
        return 'i';
    }

    single(character.to_lowercase()).unwrap_or(character)
}

fn single(mut characters: impl Iterator<Item = char>) -> Option<char> {
    let first = characters.next()?;
    characters.next().is_none().then_some(first)
}

/// Uppercase keysym, as applied by Caps Lock when the key type ignores Lock.
pub(crate) fn to_upper(keysym: u32) -> u32 {
    let Some(character) = to_char(keysym) else {
        return keysym;
    };

    let upper = upper_char(character);

    if upper == character {
        return keysym;
    }

    // Unicode-encoded keysyms stay Unicode-encoded unless the result is
    // Latin-1, like libxkbcommon.
    if keysym >= UNICODE_OFFSET && !is_latin1_printable(u32::from(upper)) {
        return u32::from(upper) + UNICODE_OFFSET;
    }

    from_char(upper)
}

/// Keysym has an uppercase counterpart.
pub(crate) fn is_lower(keysym: u32) -> bool {
    to_char(keysym).is_some_and(|character| upper_char(character) != character)
}

/// Keysym has a lowercase counterpart.
pub(crate) fn is_upper(keysym: u32) -> bool {
    to_char(keysym).is_some_and(|character| lower_char(character) != character)
}

pub(crate) fn is_keypad(keysym: u32) -> bool {
    (KEYPAD_FIRST..=KEYPAD_LAST).contains(&keysym)
}
