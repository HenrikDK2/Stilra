//! XKB v1 text keymap parser: sections into plain definitions.
//!
//! Only what a client needs to turn key events into keysyms is kept:
//! keycodes, key types, the interprets that bind virtual modifiers and key
//! repeat, key symbols and the modifier map. Actions, indicators and geometry
//! are skipped. Includes are already resolved in keymaps compositors send.

mod compat;
mod cursor;
pub(crate) mod mods;
mod symbols;
mod types;

pub(crate) use compat::{Interpret, Predicate};
use cursor::Cursor;
pub(crate) use mods::ModifierNames;
pub(crate) use symbols::{GroupDef, GroupMode, KeyDef, ModMapEntry, ModMapTarget};
pub(crate) use types::TypeDef;

use crate::Error;
use crate::lexer::{TokenKind, tokenize};
use std::collections::HashMap;

/// Everything parsed from one keymap, before compilation into lookup tables.
#[derive(Default)]
pub(crate) struct Source<'a> {
    /// Key name -> XKB keycode (evdev code + 8).
    pub keycodes: HashMap<&'a str, u32>,

    /// Alias key name -> real key name.
    pub aliases: HashMap<&'a str, &'a str>,

    pub modifiers: ModifierNames<'a>,
    pub types: Vec<TypeDef<'a>>,
    pub type_indices: HashMap<&'a str, usize>,
    pub interprets: Vec<Interpret>,

    /// Field values set by `interpret.field = value;` for later interprets.
    pub interpret_defaults: compat::Defaults,

    pub keys: Vec<KeyDef<'a>>,
    pub modifier_map: Vec<ModMapEntry<'a>>,
}

impl<'a> Source<'a> {
    /// XKB keycode of a key name, following one level of aliasing.
    pub fn keycode(&self, name: &str) -> Option<u32> {
        let real = self.aliases.get(name).copied().unwrap_or(name);
        self.keycodes.get(real).copied()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Keycodes,
    Types,
    Compat,
    Symbols,
    Other,
}

pub(crate) fn parse(text: &str) -> Result<Source<'_>, Error> {
    let mut cursor = Cursor::new(tokenize(text)?);
    let mut source = Source::default();
    let wrapped = skip_header(&mut cursor, "xkb_keymap")?;

    if wrapped {
        cursor.expect(b'{', "expected { after xkb_keymap")?;
    }

    while let Some(kind) = cursor.peek() {
        if kind == TokenKind::Punct(b'}') && wrapped {
            break;
        }

        if kind == TokenKind::Punct(b';') {
            cursor.next();
            continue;
        }

        parse_section(&mut cursor, &mut source)?;
    }

    if wrapped {
        cursor.expect(b'}', "unterminated xkb_keymap")?;
        cursor.eat(b';');
        if cursor.peek().is_some() {
            return Err(cursor.error("unexpected input after xkb_keymap"));
        }
    }

    Ok(source)
}

/// Skips flags (`default`, `partial`, ...) and checks for keyword `wanted`.
/// Returns false and consumes nothing when the keymap has no `xkb_keymap` wrapper.
fn skip_header(cursor: &mut Cursor<'_>, wanted: &str) -> Result<bool, Error> {
    let mut offset = 0;

    while let Some(TokenKind::Ident(word)) = cursor.peek_at(offset) {
        if word == wanted {
            for _ in 0..=offset {
                cursor.next();
            }

            if let Some(TokenKind::Str(_)) = cursor.peek() {
                cursor.next();
            }

            return Ok(true);
        }

        if word.starts_with("xkb_") {
            return Ok(false);
        }

        offset += 1;
    }

    Err(cursor.error("expected xkb_keymap"))
}

fn parse_section<'a>(cursor: &mut Cursor<'a>, source: &mut Source<'a>) -> Result<(), Error> {
    let section = loop {
        let word = cursor.ident("expected section")?;

        if let Some(section) = section_kind(word) {
            break section;
        }
    };

    if let Some(TokenKind::Str(_)) = cursor.peek() {
        cursor.next();
    }

    cursor.expect(b'{', "expected { after section name")?;

    while !cursor.eat(b'}') {
        if cursor.peek().is_none() {
            return Err(cursor.error("unterminated section"));
        }

        parse_statement(cursor, source, section)?;
    }

    cursor.expect(b';', "expected ; after section")
}

fn section_kind(word: &str) -> Option<Section> {
    let section = match word {
        "xkb_keycodes" => Section::Keycodes,
        "xkb_types" => Section::Types,
        "xkb_compatibility" | "xkb_compat" | "xkb_compatibility_map" => Section::Compat,
        "xkb_symbols" => Section::Symbols,
        _ if word.starts_with("xkb_") => Section::Other,
        _ => return None,
    };

    Some(section)
}

fn parse_statement<'a>(
    cursor: &mut Cursor<'a>,
    source: &mut Source<'a>,
    section: Section,
) -> Result<(), Error> {
    if cursor.peek() == Some(TokenKind::Ident("virtual_modifiers")) {
        cursor.next();
        return source.modifiers.declare(cursor);
    }

    match section {
        Section::Keycodes => parse_keycode(cursor, source),
        Section::Types => types::parse_statement(cursor, source),
        Section::Compat => compat::parse_statement(cursor, source),
        Section::Symbols => symbols::parse_statement(cursor, source),
        Section::Other => {
            skip(cursor);
            Ok(())
        }
    }
}

/// `<NAME> = 38;` or `alias <AB12> = <AC12>;`; other statements are skipped.
fn parse_keycode<'a>(cursor: &mut Cursor<'a>, source: &mut Source<'a>) -> Result<(), Error> {
    match cursor.peek() {
        Some(TokenKind::KeyName(name)) => {
            cursor.next();
            cursor.expect(b'=', "expected = after key name")?;
            let keycode = cursor.integer("expected keycode")?;
            source.keycodes.insert(name, keycode);
            cursor.expect(b';', "expected ; after keycode")
        }
        Some(TokenKind::Ident("alias")) => {
            cursor.next();
            let alias = cursor.key_name("expected alias name")?;
            cursor.expect(b'=', "expected = after alias")?;
            let real = cursor.key_name("expected key name")?;
            source.aliases.insert(alias, real);
            cursor.expect(b';', "expected ; after alias")
        }
        _ => {
            skip(cursor);
            Ok(())
        }
    }
}

/// Skips an unsupported statement; guarantees progress on a stray closer.
pub(crate) fn skip(cursor: &mut Cursor<'_>) {
    if cursor.is_punct(b']') || cursor.is_punct(b')') {
        cursor.next();
        return;
    }

    cursor.skip_statement();
}
