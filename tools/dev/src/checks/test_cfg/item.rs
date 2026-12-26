//! Find the end of one test-gated Rust declaration or delimited entry.

use crate::common::rustlex::{Kind, Token};
use std::collections::BTreeMap;

fn word(tokens: &[Token], at: usize) -> &str {
    tokens.get(at).map_or("", |token| token.value.as_str())
}

fn identifier(tokens: &[Token], at: usize) -> bool {
    tokens.get(at).is_some_and(|token| token.kind == Kind::Id)
}

/// The first token after a group. Const expressions within angle brackets can contain comparisons.
pub(super) fn group_end(tokens: &[Token], start: usize) -> Option<usize> {
    let open = word(tokens, start);
    let close = match open {
        "(" => ")",
        "[" => "]",
        "{" => "}",
        "<" => ">",
        _ => return None,
    };

    let (mut depth, mut at) = (1, start + 1);
    while let Some(token) = tokens.get(at) {
        match token.value.as_str() {
            token if token == open => depth += 1,
            token if token == close => {
                depth -= 1;
                if depth == 0 {
                    return Some(at + 1);
                }
            }
            "(" | "[" | "{" if open == "<" => {
                at = group_end(tokens, at)?;
                continue;
            }
            ")" | "]" | "}" | ";" if open == "<" => return None,
            _ => {}
        }

        at += 1;
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Code,
    Fields,
    Variants,
}

/// Track typed fields separately from expression entries, where `<` may be a comparison.
#[derive(Default)]
pub(super) struct Scopes {
    open: Vec<Scope>,
    bodies: BTreeMap<usize, Scope>,
}

impl Scopes {
    pub(super) fn in_fields(&self) -> bool {
        self.open.last() == Some(&Scope::Fields)
    }

    pub(super) fn step(&mut self, tokens: &[Token], at: usize) {
        let token = word(tokens, at);
        match token {
            "struct" | "union" | "enum" | "fn" if identifier(tokens, at + 1) => {
                if let Some(body) = field_body(tokens, at + 2, token) {
                    let scope = if token == "enum" {
                        Scope::Variants
                    } else {
                        Scope::Fields
                    };

                    self.bodies.insert(body, scope);
                }
            }
            "(" | "{" | "[" => {
                let scope = self.bodies.remove(&at).unwrap_or_else(|| {
                    if at >= 2
                        && token != "["
                        && self.open.last() == Some(&Scope::Variants)
                        && identifier(tokens, at - 1)
                        && matches!(word(tokens, at - 2), "{" | "," | "]")
                    {
                        Scope::Fields
                    } else {
                        Scope::Code
                    }
                });
                self.open.push(scope);
            }
            ")" | "]" | "}" => {
                self.open.pop();
            }
            _ => {}
        }
    }
}

fn field_body(tokens: &[Token], mut at: usize, item: &str) -> Option<usize> {
    if word(tokens, at) == "<" {
        at = group_end(tokens, at)?;
    }
    if matches!(item, "struct" | "fn") && word(tokens, at) == "(" {
        return Some(at);
    }
    if item == "fn" {
        return None;
    }

    while let Some(token) = tokens.get(at) {
        at = match token.value.as_str() {
            "{" => return Some(at),
            "(" | "[" | "<" => group_end(tokens, at)?,
            ";" | "}" | ")" | "]" => return None,
            _ => at + 1,
        };
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Declaration {
    Body,
    Semicolon,
}

fn declaration(tokens: &[Token], mut at: usize) -> Option<Declaration> {
    if word(tokens, at) == "pub" {
        at += 1;
        if word(tokens, at) == "(" {
            at = group_end(tokens, at)?;
        }
    }

    loop {
        let next = word(tokens, at + 1);
        match word(tokens, at) {
            "async" | "unsafe" | "safe" | "auto" | "default" => {}
            "const" if matches!(next, "fn" | "unsafe" | "async" | "extern") => {}
            "const" if next != "{" => return Some(Declaration::Semicolon),
            "extern" if next == "crate" => return Some(Declaration::Semicolon),
            "let" | "static" | "type" | "use" => return Some(Declaration::Semicolon),
            "fn" | "struct" | "enum" | "trait" | "impl" | "mod" | "extern" => {
                return Some(Declaration::Body);
            }
            "union" if identifier(tokens, at + 1) => return Some(Declaration::Body),
            "macro_rules" if next == "!" => return Some(Declaration::Body),
            _ => return None,
        }

        at += 1;
    }
}

fn declaration_end(tokens: &[Token], mut at: usize, declaration: Declaration) -> Option<usize> {
    while let Some(token) = tokens.get(at) {
        at = match token.value.as_str() {
            "{" if declaration == Declaration::Body => return group_end(tokens, at),
            "<" if declaration == Declaration::Body => group_end(tokens, at)?,
            "(" | "[" | "{" => group_end(tokens, at)?,
            ";" => return Some(at + 1),
            "}" | ")" | "]" => return None,
            _ => at + 1,
        };
    }
    None
}

fn block_expression(tokens: &[Token], start: usize) -> bool {
    match word(tokens, start) {
        "{" | "if" | "match" | "for" | "while" | "loop" | "unsafe" | "const" | "async" => {
            return true;
        }
        _ => {}
    }

    let mut at = start + usize::from(word(tokens, start) == "::");
    while identifier(tokens, at) {
        match word(tokens, at + 1) {
            "::" => at += 2,
            "!" => return word(tokens, at + 2) == "{",
            _ => return false,
        }
    }
    false
}

fn entry_end(tokens: &[Token], start: usize, in_fields: bool) -> Option<usize> {
    let (mut at, mut block) = (start, block_expression(tokens, start));
    while let Some(token) = tokens.get(at) {
        let previous = at.checked_sub(1).map_or("", |prior| word(tokens, prior));
        at = match token.value.as_str() {
            "," | ";" => return Some(at + 1),
            "}" | ")" | "]" => return (at > start).then_some(at),
            "=>" => {
                block = block_expression(tokens, at + 1);
                at + 1
            }
            "<" if in_fields || previous == "::" => group_end(tokens, at)?,
            "<" if at == start || matches!(previous, ":" | "=>") => group_end(tokens, at)
                .filter(|&end| word(tokens, end) == "::")
                .unwrap_or(at + 1),
            "{" if block => {
                let end = group_end(tokens, at)?;
                match word(tokens, end) {
                    "," | ";" => return Some(end + 1),
                    "else" | "=>" | "." | "?" | "as" => end,
                    "{" if matches!(previous, "if" | "while" | "in" | "match" | "=") => end,
                    _ => return Some(end),
                }
            }
            "(" | "[" | "{" => group_end(tokens, at)?,
            _ => at + 1,
        };
    }
    None
}

pub(super) fn item_end(tokens: &[Token], at: usize, in_fields: bool) -> Option<usize> {
    if !in_fields && let Some(declaration) = declaration(tokens, at) {
        return declaration_end(tokens, at, declaration);
    }
    entry_end(tokens, at, in_fields)
}
