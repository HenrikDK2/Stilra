//! `xkb_types` section: `type "NAME" { modifiers = ...; map[...] = LevelN; ... };`

use super::Source;
use super::cursor::{Cursor, numbered_name};
use crate::Error;
use crate::lexer::TokenKind;
use std::collections::HashMap;

pub(crate) struct TypeDef<'a> {
    pub name: &'a str,

    /// Modifiers the type looks at, in declared (unresolved) bits.
    pub modifiers: u32,

    pub entries: Vec<TypeEntryDef>,

    /// Number of levels: highest level named by a map entry or level name.
    pub level_count: u32,
}

#[derive(Clone, Copy)]
pub(crate) struct TypeEntryDef {
    /// Modifier combination that selects `level`, in declared bits.
    pub modifiers: u32,

    /// Zero-based shift level.
    pub level: u32,

    /// Modifiers kept unconsumed when this entry matches, in declared bits.
    pub preserve: u32,
}

pub(super) fn parse_statement<'a>(
    cursor: &mut Cursor<'a>,
    source: &mut Source<'a>,
) -> Result<(), Error> {
    if cursor.peek() != Some(TokenKind::Ident("type")) {
        super::skip(cursor);
        return Ok(());
    }

    cursor.next();

    let Some(TokenKind::Str(name)) = cursor.next() else {
        return Err(cursor.error("expected type name"));
    };

    cursor.expect(b'{', "expected { after type name")?;

    let mut definition = TypeDef {
        name,
        modifiers: 0,
        entries: Vec::new(),
        level_count: 1,
    };
    let mut entry_indices = HashMap::new();

    while !cursor.eat(b'}') {
        if cursor.peek().is_none() {
            return Err(cursor.error("unterminated type"));
        }

        parse_field(cursor, source, &mut definition, &mut entry_indices)?;
    }

    cursor.expect(b';', "expected ; after type")?;
    if let Some(&index) = source.type_indices.get(name) {
        source.types[index] = definition;
    } else {
        source.type_indices.insert(name, source.types.len());
        source.types.push(definition);
    }
    Ok(())
}

fn parse_field<'a>(
    cursor: &mut Cursor<'a>,
    source: &Source<'a>,
    definition: &mut TypeDef<'a>,
    entry_indices: &mut HashMap<u32, usize>,
) -> Result<(), Error> {
    let field = cursor.ident("expected type field")?;

    match field.to_ascii_lowercase().as_str() {
        "modifiers" => {
            cursor.expect(b'=', "expected = after modifiers")?;
            definition.modifiers = source.modifiers.mask(cursor)?;
        }
        "map" => {
            let modifiers = bracketed_mask(cursor, source)?;
            cursor.expect(b'=', "expected = after map")?;
            let level = parse_level(cursor)?;
            entry(definition, entry_indices, modifiers).level = level;
            definition.level_count = definition.level_count.max(level + 1);
        }
        "preserve" => {
            let modifiers = bracketed_mask(cursor, source)?;
            cursor.expect(b'=', "expected = after preserve")?;
            entry(definition, entry_indices, modifiers).preserve = source.modifiers.mask(cursor)?;
        }
        "level_name" | "levelname" => {
            cursor.expect(b'[', "expected [ after level_name")?;
            let level = parse_level(cursor)?;
            definition.level_count = definition.level_count.max(level + 1);
            cursor.expect(b']', "expected ] after level")?;
            cursor.skip_statement();
            return Ok(());
        }
        _ => {
            cursor.skip_statement();
            return Ok(());
        }
    }

    cursor.expect(b';', "expected ; after type field")
}

fn bracketed_mask<'a>(cursor: &mut Cursor<'a>, source: &Source<'a>) -> Result<u32, Error> {
    cursor.expect(b'[', "expected [")?;
    let mask = source.modifiers.mask(cursor)?;
    cursor.expect(b']', "expected ]")?;

    Ok(mask)
}

/// Entry for `modifiers`, created at level 1 when only `preserve` names it.
fn entry<'d>(
    definition: &'d mut TypeDef<'_>,
    entry_indices: &mut HashMap<u32, usize>,
    modifiers: u32,
) -> &'d mut TypeEntryDef {
    let index = *entry_indices.entry(modifiers).or_insert_with(|| {
        let index = definition.entries.len();
        definition.entries.push(TypeEntryDef {
            modifiers,
            level: 0,
            preserve: 0,
        });
        index
    });

    &mut definition.entries[index]
}

/// `Level3` or `3`, returned zero-based.
fn parse_level(cursor: &mut Cursor<'_>) -> Result<u32, Error> {
    let level = match cursor.next() {
        Some(TokenKind::Int(value)) => value,
        Some(TokenKind::Ident(word)) => numbered_name(word).ok_or(cursor.error("bad level"))?,
        _ => return Err(cursor.error("expected level")),
    };

    level
        .checked_sub(1)
        .ok_or(cursor.error("levels start at 1"))
}
