//! `xkb_compatibility` section: the interprets that bind virtual modifiers
//! and key repeat to keys by keysym. Actions and indicators are skipped.

use super::Source;
use super::cursor::Cursor;
use super::symbols::keysym;
use crate::Error;
use crate::lexer::TokenKind;

/// How an interpret's modifiers must relate to a key's modifier map.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Predicate {
    NoneOf,
    AnyOfOrNone,
    AnyOf,
    AllOf,
    Exactly,
}

#[derive(Clone, Copy)]
pub(crate) struct Interpret {
    /// Keysym the interpret applies to; `None` matches any keysym.
    pub keysym: Option<u32>,

    pub predicate: Predicate,

    /// Real modifiers for `predicate`.
    pub modifiers: u32,

    /// Declared bit of the virtual modifier bound to matching keys, if any.
    pub virtual_modifier: u32,

    /// Applies its modifier map only to the first level (`useModMapMods=level1`).
    pub level_one_only: bool,

    pub repeat: bool,
}

/// Values set by `interpret.field = value;` statements for later interprets.
#[derive(Clone, Copy, Default)]
pub(crate) struct Defaults {
    level_one_only: bool,
    repeat: bool,
}

pub(super) fn parse_statement<'a>(
    cursor: &mut Cursor<'a>,
    source: &mut Source<'a>,
) -> Result<(), Error> {
    if cursor.peek() != Some(TokenKind::Ident("interpret")) {
        super::skip(cursor);
        return Ok(());
    }

    cursor.next();
    let mut defaults = source.interpret_defaults;

    if cursor.eat(b'.') {
        let field = cursor.ident("expected interpret field")?;
        cursor.expect(b'=', "expected = after interpret field")?;
        set_field(cursor, source, &mut defaults, None, field)?;
        source.interpret_defaults = defaults;
        return cursor.expect(b';', "expected ; after interpret default");
    }

    let symbol = cursor
        .next()
        .ok_or(cursor.error("expected interpret keysym"))?;
    let keysym = match symbol {
        TokenKind::Ident(word) if word.eq_ignore_ascii_case("any") => Some(None),
        token => keysym(token).map(Some),
    };
    let mut interpret = parse_head(cursor, source, keysym.flatten())?;
    interpret.level_one_only = defaults.level_one_only;
    interpret.repeat = defaults.repeat;
    cursor.expect(b'{', "expected { after interpret")?;

    while !cursor.eat(b'}') {
        if cursor.peek().is_none() {
            return Err(cursor.error("unterminated interpret"));
        }

        let field = cursor.ident("expected interpret field")?;

        if !cursor.eat(b'=') {
            cursor.skip_statement();
            continue;
        }

        set_field(cursor, source, &mut defaults, Some(&mut interpret), field)?;
        cursor.expect(b';', "expected ; after interpret field")?;
    }

    if keysym.is_some() {
        source.interprets.push(interpret);
    }
    cursor.expect(b';', "expected ; after interpret")
}

/// Modifiers after `Sym`: `+Predicate(mods)` or `+mods`.
fn parse_head<'a>(
    cursor: &mut Cursor<'a>,
    source: &Source<'a>,
    keysym: Option<u32>,
) -> Result<Interpret, Error> {
    let mut interpret = Interpret {
        keysym,
        predicate: Predicate::AnyOfOrNone,
        modifiers: u32::MAX,
        virtual_modifier: 0,
        level_one_only: false,
        repeat: false,
    };

    if !cursor.eat(b'+') {
        return Ok(interpret);
    }

    let named = match cursor.peek() {
        Some(TokenKind::Ident(word)) if cursor.peek_at(1) == Some(TokenKind::Punct(b'(')) => {
            predicate(word)
        }
        _ => None,
    };

    if let Some(predicate) = named {
        cursor.next();
        cursor.expect(b'(', "expected (")?;
        interpret.predicate = predicate;
        interpret.modifiers = source.modifiers.mask(cursor)?;
        cursor.expect(b')', "expected )")?;
    } else {
        interpret.predicate = Predicate::Exactly;
        interpret.modifiers = source.modifiers.mask(cursor)?;
    }

    interpret.modifiers &= super::mods::REAL_MASK;

    Ok(interpret)
}

fn predicate(word: &str) -> Option<Predicate> {
    let predicate = match word.to_ascii_lowercase().as_str() {
        "noneof" => Predicate::NoneOf,
        "anyofornone" => Predicate::AnyOfOrNone,
        "anyof" => Predicate::AnyOf,
        "allof" => Predicate::AllOf,
        "exactly" => Predicate::Exactly,
        _ => return None,
    };

    Some(predicate)
}

/// Applies `field = value` to `interpret`, or to the defaults when it is `None`.
fn set_field<'a>(
    cursor: &mut Cursor<'a>,
    source: &Source<'a>,
    defaults: &mut Defaults,
    interpret: Option<&mut Interpret>,
    field: &str,
) -> Result<(), Error> {
    match field.to_ascii_lowercase().as_str() {
        "repeat" => {
            let repeat = boolean(cursor)?;

            match interpret {
                Some(interpret) => interpret.repeat = repeat,
                None => defaults.repeat = repeat,
            }
        }
        "usemodmapmods" | "usemodmap" => {
            let level_one_only = cursor
                .ident("expected level")?
                .eq_ignore_ascii_case("level1");

            match interpret {
                Some(interpret) => interpret.level_one_only = level_one_only,
                None => defaults.level_one_only = level_one_only,
            }
        }
        "virtualmodifier" | "virtualmod" => {
            let name = cursor.ident("expected virtual modifier")?;
            let bit = source.modifiers.bit(name).unwrap_or(0) & !super::mods::REAL_MASK;

            if let Some(interpret) = interpret {
                interpret.virtual_modifier = bit;
            }
        }
        _ => skip_value(cursor),
    }

    Ok(())
}

/// Skips a field value up to (not including) its `;`.
fn skip_value(cursor: &mut Cursor<'_>) {
    while !cursor.is_punct(b';') && !cursor.is_punct(b'}') && cursor.peek().is_some() {
        if cursor.is_punct(b'(') || cursor.is_punct(b'[') || cursor.is_punct(b'{') {
            cursor.skip_group();
        } else {
            cursor.next();
        }
    }
}

fn boolean(cursor: &mut Cursor<'_>) -> Result<bool, Error> {
    let word = cursor.ident("expected boolean")?;
    Ok(matches!(
        word.to_ascii_lowercase().as_str(),
        "true" | "yes" | "on"
    ))
}
