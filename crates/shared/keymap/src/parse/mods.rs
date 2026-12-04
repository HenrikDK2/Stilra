//! Modifier names, `virtual_modifiers` declarations and mask expressions.
//!
//! Masks use xkbcommon's modifier index space: bits 0..8 are the real
//! modifiers (Shift, Lock, Control, Mod1..Mod5), bit 8 + n is the n-th
//! declared virtual modifier. Compositors send wl_keyboard.modifiers masks in
//! the same space.

use super::cursor::Cursor;
use crate::Error;
use crate::lexer::TokenKind;

pub(crate) const REAL_MODIFIER_COUNT: usize = 8;
pub(crate) const REAL_MASK: u32 = 0xff;
const ALL_MODIFIERS: u32 = u32::MAX;
const MAX_MODIFIERS: usize = 32;

/// Deepest parenthesis nesting accepted in a mask expression.
const MAX_NESTING: usize = 16;

const REAL_NAMES: [&str; REAL_MODIFIER_COUNT] = [
    "shift", "lock", "control", "mod1", "mod2", "mod3", "mod4", "mod5",
];

pub(crate) struct VirtualModifier<'a> {
    pub name: &'a str,

    /// Mapping given in the declaration (`Hyper=0x4000`), if any.
    pub explicit: Option<u32>,
}

/// Virtual modifiers in declaration order; shared by all sections.
#[derive(Default)]
pub(crate) struct ModifierNames<'a> {
    pub virtuals: Vec<VirtualModifier<'a>>,
}

impl<'a> ModifierNames<'a> {
    /// Bit for a real or virtual modifier name, if known.
    pub fn bit(&self, name: &str) -> Option<u32> {
        if let Some(index) = real_index(name) {
            return Some(1 << index);
        }

        self.virtuals
            .iter()
            .position(|modifier| modifier.name == name)
            .map(|index| 1 << (REAL_MODIFIER_COUNT + index))
    }

    /// Parses `virtual_modifiers A, B = mask, ...;` after the keyword.
    pub fn declare(&mut self, cursor: &mut Cursor<'a>) -> Result<(), Error> {
        loop {
            let name = cursor.ident("expected virtual modifier name")?;

            let explicit = if cursor.eat(b'=') {
                Some(self.mask(cursor)?)
            } else {
                None
            };

            self.add(name, explicit);

            if !cursor.eat(b',') {
                break;
            }
        }

        cursor.expect(b';', "expected ; after virtual_modifiers")
    }

    fn add(&mut self, name: &'a str, explicit: Option<u32>) {
        if real_index(name).is_some() {
            return;
        }

        if let Some(existing) = self
            .virtuals
            .iter_mut()
            .find(|modifier| modifier.name == name)
        {
            existing.explicit = explicit.or(existing.explicit);
            return;
        }

        if REAL_MODIFIER_COUNT + self.virtuals.len() < MAX_MODIFIERS {
            self.virtuals.push(VirtualModifier { name, explicit });
        }
    }

    /// Parses a mask expression: `Shift+Lock`, `none`, `all`, `0x4000`, `Mod1|Mod4`.
    /// Unknown names contribute nothing, like an unbound virtual modifier.
    pub fn mask(&self, cursor: &mut Cursor<'a>) -> Result<u32, Error> {
        self.nested_mask(cursor, 0)
    }

    fn nested_mask(&self, cursor: &mut Cursor<'a>, depth: usize) -> Result<u32, Error> {
        if depth > MAX_NESTING {
            return Err(cursor.error("modifier expression nested too deeply"));
        }

        let mut mask = self.term(cursor, depth)?;

        while cursor.eat(b'+') || cursor.eat(b'|') {
            mask |= self.term(cursor, depth)?;
        }

        Ok(mask)
    }

    fn term(&self, cursor: &mut Cursor<'a>, depth: usize) -> Result<u32, Error> {
        match cursor.next() {
            Some(TokenKind::Int(value)) => Ok(value),
            Some(TokenKind::Ident(word)) if word.eq_ignore_ascii_case("none") => Ok(0),
            Some(TokenKind::Ident(word)) if word.eq_ignore_ascii_case("all") => Ok(ALL_MODIFIERS),
            Some(TokenKind::Ident(word)) => Ok(self.bit(word).unwrap_or(0)),
            Some(TokenKind::Punct(b'(')) => {
                let mask = self.nested_mask(cursor, depth + 1)?;
                cursor.expect(b')', "expected )")?;
                Ok(mask)
            }
            _ => Err(cursor.error("expected modifier")),
        }
    }
}

/// Index of a real modifier name; `Ctrl` is accepted as an alias of `Control`.
pub(crate) fn real_index(name: &str) -> Option<usize> {
    if name.eq_ignore_ascii_case("ctrl") {
        return Some(2);
    }

    REAL_NAMES
        .iter()
        .position(|real| real.eq_ignore_ascii_case(name))
}
