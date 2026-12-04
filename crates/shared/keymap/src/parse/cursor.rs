//! Token cursor with the small set of moves the section parsers need.

use crate::Error;
use crate::lexer::{Token, TokenKind};

pub(crate) struct Cursor<'a> {
    tokens: Vec<Token<'a>>,
    position: usize,
}

impl<'a> Cursor<'a> {
    pub fn new(tokens: Vec<Token<'a>>) -> Self {
        Self {
            tokens,
            position: 0,
        }
    }

    pub fn peek(&self) -> Option<TokenKind<'a>> {
        self.peek_at(0)
    }

    /// Token `offset` places ahead of the current one.
    pub fn peek_at(&self, offset: usize) -> Option<TokenKind<'a>> {
        self.tokens
            .get(self.position + offset)
            .map(|token| token.kind)
    }

    pub fn next(&mut self) -> Option<TokenKind<'a>> {
        let kind = self.peek()?;
        self.position += 1;

        Some(kind)
    }

    /// Line of the current token, or of the last one at the end of input.
    pub fn line(&self) -> u32 {
        self.tokens
            .get(self.position)
            .or(self.tokens.last())
            .map_or(1, |token| token.line)
    }

    pub fn error(&self, message: &'static str) -> Error {
        Error::new(self.line(), message)
    }

    pub fn is_punct(&self, wanted: u8) -> bool {
        self.peek() == Some(TokenKind::Punct(wanted))
    }

    /// Consumes `wanted` if it is next.
    pub fn eat(&mut self, wanted: u8) -> bool {
        let found = self.is_punct(wanted);

        if found {
            self.position += 1;
        }

        found
    }

    pub fn expect(&mut self, wanted: u8, message: &'static str) -> Result<(), Error> {
        if self.eat(wanted) {
            Ok(())
        } else {
            Err(self.error(message))
        }
    }

    pub fn ident(&mut self, message: &'static str) -> Result<&'a str, Error> {
        match self.peek() {
            Some(TokenKind::Ident(word)) => {
                self.position += 1;
                Ok(word)
            }
            _ => Err(self.error(message)),
        }
    }

    pub fn key_name(&mut self, message: &'static str) -> Result<&'a str, Error> {
        match self.peek() {
            Some(TokenKind::KeyName(name)) => {
                self.position += 1;
                Ok(name)
            }
            _ => Err(self.error(message)),
        }
    }

    pub fn integer(&mut self, message: &'static str) -> Result<u32, Error> {
        match self.peek() {
            Some(TokenKind::Int(value)) => {
                self.position += 1;
                Ok(value)
            }
            _ => Err(self.error(message)),
        }
    }

    /// Consumes an optional `[index]` suffix and returns the index.
    /// Accepts `[2]` and named forms such as `[Group2]` or `[Level3]`.
    pub fn index(&mut self) -> Result<Option<u32>, Error> {
        if !self.eat(b'[') {
            return Ok(None);
        }

        let index = match self.next() {
            Some(TokenKind::Int(value)) => value,
            Some(TokenKind::Ident(word)) => numbered_name(word).ok_or(self.error("bad index"))?,
            _ => return Err(self.error("bad index")),
        };

        self.expect(b']', "expected ]")?;

        Ok(Some(index))
    }

    /// Skips the rest of a statement, through its `;` at nesting depth 0.
    /// A closing brace at depth 0 ends the enclosing block and is left in place.
    pub fn skip_statement(&mut self) {
        let mut depth = 0usize;

        while let Some(kind) = self.peek() {
            match kind {
                TokenKind::Punct(b'{' | b'[' | b'(') => depth += 1,
                TokenKind::Punct(b'}' | b']' | b')') if depth == 0 => return,
                TokenKind::Punct(b'}' | b']' | b')') => depth -= 1,
                TokenKind::Punct(b';') if depth == 0 => {
                    self.position += 1;
                    return;
                }
                _ => (),
            }

            self.position += 1;
        }
    }

    /// Skips a bracketed group starting at the current opener, through its closer.
    pub fn skip_group(&mut self) {
        let mut depth = 0usize;

        while let Some(kind) = self.next() {
            match kind {
                TokenKind::Punct(b'{' | b'[' | b'(') => depth += 1,
                TokenKind::Punct(b'}' | b']' | b')') => depth = depth.saturating_sub(1),
                _ => (),
            }

            if depth == 0 {
                return;
            }
        }
    }
}

/// Parses the number at the end of names like `Group2`, `Level3` or `Mod5`.
pub(crate) fn numbered_name(word: &str) -> Option<u32> {
    let digits = word.trim_start_matches(|character: char| character.is_ascii_alphabetic());

    if digits.is_empty() || digits.len() == word.len() {
        return None;
    }

    digits.parse().ok()
}
