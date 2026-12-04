//! `xkb_symbols` section: `key <NAME> { ... };` and `modifier_map`.

use super::Source;
use super::cursor::{Cursor, numbered_name};
use super::mods::real_index;
use crate::Error;
use crate::keysym;
use crate::lexer::TokenKind;

/// XKB keymaps have at most four groups; higher indices are ignored.
pub(crate) const MAX_GROUPS: usize = 4;

/// What happens when the active group is beyond a key's groups.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) enum GroupMode {
    #[default]
    Wrap,
    Clamp,

    /// Use this zero-based group.
    Redirect(u8),
}

#[derive(Default)]
pub(crate) struct GroupDef<'a> {
    /// Explicit `type[n]=` for this group.
    pub type_name: Option<&'a str>,

    /// First keysym per level; 0 is NoSymbol.
    pub keysyms: Vec<u32>,
}

#[derive(Default)]
pub(crate) struct KeyDef<'a> {
    pub name: &'a str,
    pub groups: Vec<GroupDef<'a>>,

    /// `type=` without index: type for groups without their own.
    pub default_type: Option<&'a str>,

    pub repeat: Option<bool>,

    /// Explicit `virtualMods=`, in declared bits.
    pub virtual_modifiers: Option<u32>,

    pub group_mode: GroupMode,

    /// Key has an explicit action list; interprets are not applied to it.
    pub explicit_actions: bool,
}

pub(crate) enum ModMapTarget<'a> {
    Key(&'a str),
    Keysym(u32),
}

pub(crate) struct ModMapEntry<'a> {
    /// Real modifier index 0..8.
    pub modifier: usize,
    pub target: ModMapTarget<'a>,
}

pub(super) fn parse_statement<'a>(
    cursor: &mut Cursor<'a>,
    source: &mut Source<'a>,
) -> Result<(), Error> {
    while let Some(TokenKind::Ident("override" | "augment" | "replace")) = cursor.peek() {
        cursor.next();
    }

    match cursor.peek() {
        Some(TokenKind::Ident("key")) if cursor.peek_at(1) != Some(TokenKind::Punct(b'.')) => {
            cursor.next();
            parse_key(cursor, source)
        }
        Some(TokenKind::Ident("modifier_map" | "modmap" | "mod_map")) => {
            cursor.next();
            parse_modifier_map(cursor, source)
        }
        _ => {
            super::skip(cursor);
            Ok(())
        }
    }
}

fn parse_key<'a>(cursor: &mut Cursor<'a>, source: &mut Source<'a>) -> Result<(), Error> {
    let name = cursor.key_name("expected key name")?;
    cursor.expect(b'{', "expected { after key name")?;

    let mut key = KeyDef {
        name,
        ..KeyDef::default()
    };

    let mut implicit_groups = 0;

    while !cursor.eat(b'}') {
        if cursor.is_punct(b'[') {
            let keysyms = parse_keysym_list(cursor)?;
            set_keysyms(&mut key, implicit_groups, keysyms);
            implicit_groups += 1;
        } else {
            parse_key_field(cursor, source, &mut key)?;
        }

        if !cursor.eat(b',') && !cursor.is_punct(b'}') {
            return Err(cursor.error("expected , or } in key"));
        }
    }

    cursor.expect(b';', "expected ; after key")?;
    source.keys.push(key);

    Ok(())
}

fn parse_key_field<'a>(
    cursor: &mut Cursor<'a>,
    source: &Source<'a>,
    key: &mut KeyDef<'a>,
) -> Result<(), Error> {
    let field = cursor.ident("expected key field")?.to_ascii_lowercase();
    let group = cursor
        .index()?
        .map(|index| index.saturating_sub(1) as usize);

    // Flags without a value.
    match field.as_str() {
        "groupswrap" | "wrapgroups" => {
            key.group_mode = GroupMode::Wrap;
            return Ok(());
        }
        "groupsclamp" | "clampgroups" => {
            key.group_mode = GroupMode::Clamp;
            return Ok(());
        }
        _ => cursor.expect(b'=', "expected = in key")?,
    }

    match field.as_str() {
        "type" => {
            let Some(TokenKind::Str(type_name)) = cursor.next() else {
                return Err(cursor.error("expected type name"));
            };

            match group {
                Some(group) => {
                    if let Some(entry) = group_entry(key, group) {
                        entry.type_name = Some(type_name);
                    }
                }
                None => key.default_type = Some(type_name),
            }
        }
        "symbols" => {
            let keysyms = parse_keysym_list(cursor)?;
            set_keysyms(key, group.unwrap_or(0), keysyms);
        }
        "repeat" | "repeats" | "repeating" => {
            let value = cursor.ident("expected repeat value")?.to_ascii_lowercase();

            key.repeat = match value.as_str() {
                "yes" | "true" | "on" => Some(true),
                "no" | "false" | "off" => Some(false),
                _ => None,
            };
        }
        "virtualmods" | "virtualmodifiers" | "vmods" => {
            key.virtual_modifiers = Some(source.modifiers.mask(cursor)?);
        }
        "groupsredirect" | "redirectgroups" => {
            let target = group_number(cursor)?;
            key.group_mode = GroupMode::Redirect(target);
        }
        "actions" => {
            key.explicit_actions = true;
            skip_value(cursor);
        }
        _ => skip_value(cursor),
    }

    Ok(())
}

fn group_number(cursor: &mut Cursor<'_>) -> Result<u8, Error> {
    let number = match cursor.next() {
        Some(TokenKind::Int(value)) => value,
        Some(TokenKind::Ident(word)) => numbered_name(word).ok_or(cursor.error("bad group"))?,
        _ => return Err(cursor.error("expected group")),
    };

    Ok(number.saturating_sub(1).min(u32::from(u8::MAX)) as u8)
}

/// Skips a field value (keysym or action list, call, name) up to `,` or `}`.
fn skip_value(cursor: &mut Cursor<'_>) {
    while !cursor.is_punct(b',') && !cursor.is_punct(b'}') && cursor.peek().is_some() {
        if cursor.is_punct(b'(') || cursor.is_punct(b'[') || cursor.is_punct(b'{') {
            cursor.skip_group();
        } else {
            cursor.next();
        }
    }
}

/// Group `group` of `key`, created on first use; `None` beyond [`MAX_GROUPS`].
fn group_entry<'k, 'a>(key: &'k mut KeyDef<'a>, group: usize) -> Option<&'k mut GroupDef<'a>> {
    if group >= MAX_GROUPS {
        return None;
    }

    if key.groups.len() <= group {
        key.groups.resize_with(group + 1, GroupDef::default);
    }

    Some(&mut key.groups[group])
}

/// Stores a keysym list; `None` (an action list) only marks explicit actions.
fn set_keysyms(key: &mut KeyDef<'_>, group: usize, keysyms: Option<Vec<u32>>) {
    let Some(keysyms) = keysyms else {
        key.explicit_actions = true;
        return;
    };

    if let Some(entry) = group_entry(key, group) {
        entry.keysyms = keysyms;
    }
}

/// Parses `[ a, A, {x, y}, ... ]`. Returns `None` for an action list
/// (`[ SetMods(...), ... ]`), which clients do not need.
/// A level with several keysyms keeps only its first one.
fn parse_keysym_list(cursor: &mut Cursor<'_>) -> Result<Option<Vec<u32>>, Error> {
    let is_actions = matches!(cursor.peek_at(1), Some(TokenKind::Ident(_)))
        && cursor.peek_at(2) == Some(TokenKind::Punct(b'('));

    if is_actions {
        cursor.skip_group();
        return Ok(None);
    }

    cursor.expect(b'[', "expected [")?;
    let mut keysyms = Vec::new();

    while !cursor.eat(b']') {
        if cursor.is_punct(b'{') {
            keysyms.push(parse_multiple_keysyms(cursor)?);
        } else {
            let token = cursor
                .next()
                .ok_or(cursor.error("unterminated keysym list"))?;
            keysyms.push(keysym(token).unwrap_or(0));
        }

        if !cursor.eat(b',') && !cursor.is_punct(b']') {
            return Err(cursor.error("expected , or ] in keysym list"));
        }
    }

    Ok(Some(keysyms))
}

/// `{ a, b }`: several keysyms on one level; returns the first.
fn parse_multiple_keysyms(cursor: &mut Cursor<'_>) -> Result<u32, Error> {
    cursor.expect(b'{', "expected {")?;
    let mut first = None;

    while !cursor.eat(b'}') {
        let token = cursor
            .next()
            .ok_or(cursor.error("unterminated keysym group"))?;
        first = first.or(keysym(token));
        cursor.eat(b',');
    }

    Ok(first.unwrap_or(0))
}

/// Keysym value of a token: a name (`a`, `U20AC`, `NoSymbol`), a digit
/// (`1` is the keysym for "1") or a numeric value (`0x1008ff13`).
pub(super) fn keysym(token: TokenKind<'_>) -> Option<u32> {
    const DIGIT_ZERO: u32 = 0x30;

    match token {
        TokenKind::Int(value) if value <= 9 => Some(DIGIT_ZERO + value),
        TokenKind::Int(value) => Some(value),
        TokenKind::Ident(name) => keysym::from_name(name),
        _ => None,
    }
}

fn parse_modifier_map<'a>(cursor: &mut Cursor<'a>, source: &mut Source<'a>) -> Result<(), Error> {
    let name = cursor.ident("expected modifier name")?;
    let modifier = real_index(name);
    cursor.expect(b'{', "expected { after modifier_map")?;

    while !cursor.eat(b'}') {
        let token = cursor
            .next()
            .ok_or(cursor.error("unterminated modifier_map"))?;

        let target = match token {
            TokenKind::KeyName(key) => Some(ModMapTarget::Key(key)),
            token => keysym(token).map(ModMapTarget::Keysym),
        };

        if let (Some(modifier), Some(target)) = (modifier, target) {
            source.modifier_map.push(ModMapEntry { modifier, target });
        }

        cursor.eat(b',');
    }

    cursor.expect(b';', "expected ; after modifier_map")
}
