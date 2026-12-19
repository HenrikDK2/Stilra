//! Brace-scoped item walker over Rust tokens.
//!
//! Not a parser: items are recognised only directly inside a file, `mod`, `impl`, `trait` or
//! `extern` block, so function bodies never yield symbols. It accepts broken input; a block
//! that is never closed ends at the last line.

use crate::lex::{Kind, Token, lex};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub kind: String,
    pub name: String,
    /// Enclosing `impl`, `trait` or `mod` name, or empty.
    pub parent: String,
    /// Line of the item keyword.
    pub line: usize,
    /// First line including docs and attributes.
    pub start: usize,
    /// Line of the closing `}` or `;`.
    pub end: usize,
    /// Declaration up to the body, on one line.
    pub sig: String,
    pub doc: String,
    pub test: bool,
}

const ITEM_WORDS: &[&str] = &[
    "fn",
    "struct",
    "enum",
    "trait",
    "impl",
    "mod",
    "const",
    "static",
    "type",
    "union",
    "macro_rules",
];
const MODIFIERS: &[&str] = &[
    "pub", "unsafe", "async", "const", "extern", "default", "crate", "super", "in",
];

struct Scope {
    /// Items directly inside are recorded.
    container: bool,
    item: Option<usize>,
    test: bool,
}

/// Docs and attributes seen since the last item or statement.
#[derive(Default)]
struct Pending {
    offset: Option<usize>,
    line: Option<usize>,
    doc: String,
    test: bool,
}

struct Walker<'a> {
    source: &'a str,
    tokens: &'a [Token<'a>],
    items: Vec<Item>,
    scopes: Vec<Scope>,
    pending: Pending,
}

/// Self type of an impl header: the last name outside generics, before `where`.
fn impl_name(header: &[Token]) -> String {
    let (mut angle, mut name) = (0_i32, "?");
    for token in header {
        match token.text {
            "<" => angle += 1,
            ">" => angle -= 1,
            "where" if angle == 0 => break,
            "for" | "dyn" | "mut" | "const" | "unsafe" => {}
            word if angle == 0 && token.kind == Kind::Ident => name = word,
            _ => {}
        }
    }
    name.to_string()
}

/// Index after the bracket group opening at `index`; `index` itself if none opens there.
fn skip_group(tokens: &[Token], index: usize) -> usize {
    if !tokens
        .get(index)
        .is_some_and(|t| matches!(t.text, "(" | "["))
    {
        return index;
    }
    let mut depth = 0_i32;
    for (at, token) in tokens.iter().enumerate().skip(index) {
        match token.text {
            "(" | "[" => depth += 1,
            ")" | "]" => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return at + 1;
        }
    }
    tokens.len()
}

impl Walker<'_> {
    fn container(&self) -> bool {
        self.scopes.last().is_none_or(|s| s.container)
    }

    fn in_test(&self) -> bool {
        self.scopes.last().is_some_and(|s| s.test)
    }

    fn reset(&mut self) {
        self.pending = Pending::default();
    }

    fn open(&mut self, index: usize) {
        let back = &self.tokens[index.saturating_sub(2)..index];
        let foreign = self.container() && back.iter().any(|t| t.text == "extern");
        let test = self.in_test();
        self.scopes.push(Scope {
            container: foreign,
            item: None,
            test,
        });
        self.reset();
    }

    fn close(&mut self, line: usize) {
        // A stray `}` must not pop the file itself.
        let popped = if self.scopes.is_empty() {
            None
        } else {
            self.scopes.pop()
        };
        if let Some(slot) = popped.and_then(|s| s.item) {
            self.items[slot].end = line;
        }
        self.reset();
    }

    fn step(&mut self, index: usize) -> usize {
        let token = self.tokens[index];
        match token.text {
            "{" => self.open(index),
            "}" => self.close(token.line),
            _ if self.container() => return self.in_container(index),
            _ => {}
        }
        index + 1
    }

    fn in_container(&mut self, index: usize) -> usize {
        let token = self.tokens[index];
        if token.kind == Kind::Doc {
            self.doc(token);
        } else if token.text == "#" {
            return self.attribute(index);
        } else if token.text == ";" {
            self.reset();
        } else if token.kind == Kind::Ident && ITEM_WORDS.contains(&token.text) {
            return self.item(index);
        } else if token.kind == Kind::Ident && MODIFIERS.contains(&token.text) {
            self.mark(token);
        } else if token.text == "(" && self.pending.offset.is_some() {
            return skip_group(self.tokens, index);
        }
        index + 1
    }

    fn mark(&mut self, token: Token) {
        self.pending.offset.get_or_insert(token.offset);
        self.pending.line.get_or_insert(token.line);
    }

    fn doc(&mut self, token: Token) {
        let Some(text) = token.text.strip_prefix("///") else {
            return;
        };
        self.pending.line.get_or_insert(token.line);
        if self.pending.doc.is_empty() {
            self.pending.doc = text.trim().to_string();
        }
    }

    fn attribute(&mut self, index: usize) -> usize {
        self.pending.line.get_or_insert(self.tokens[index].line);
        let bang = usize::from(self.tokens.get(index + 1).is_some_and(|t| t.text == "!"));
        let end = skip_group(self.tokens, index + 1 + bang).max(index + 1);
        let words: Vec<&str> = self.tokens[index..end]
            .iter()
            .filter(|t| t.kind == Kind::Ident)
            .map(|t| t.text)
            .collect();
        // `#[cfg(test)]`, or a test attribute such as `#[test]` and `#[tokio::test]`.
        let test = if words.first() == Some(&"cfg") {
            words.contains(&"test") && !words.contains(&"not")
        } else {
            words.last() == Some(&"test")
        };
        self.pending.test |= test;
        end
    }

    /// The `{` or `;` that ends the header starting after `index`.
    fn header_end(&self, index: usize, braces_nest: bool) -> usize {
        let mut nest = 0_i32;
        let mut at = index + 1;
        while let Some(token) = self.tokens.get(at) {
            match token.text {
                "(" | "[" => nest += 1,
                ")" | "]" => nest -= 1,
                "{" if braces_nest => nest += 1,
                "}" if braces_nest => nest -= 1,
                "{" | ";" if nest <= 0 => break,
                _ => {}
            }
            at += 1;
        }
        at
    }

    fn name(kind: &str, header: &[Token]) -> String {
        if kind == "impl" {
            return impl_name(header);
        }
        header
            .iter()
            .find(|t| t.kind == Kind::Ident && !["fn", "unsafe", "async", "mut"].contains(&t.text))
            .map_or_else(|| "?".to_string(), |t| t.text.to_string())
    }

    fn signature(&self, kind: &str, from: usize, to: usize) -> String {
        let words: Vec<&str> = self.source[from..to].split_whitespace().collect();
        let mut sig = words.join(" ");
        if ["const", "static", "type"].contains(&kind)
            && let Some((head, _)) = sig.split_once(" = ")
        {
            sig = head.to_string();
        }
        sig.chars().take(200).collect()
    }

    fn item(&mut self, index: usize) -> usize {
        let token = self.tokens[index];
        let kind = token.text;
        let next = self.tokens.get(index + 1).map_or("", |t| t.text);
        if kind == "const" && ["fn", "unsafe", "async", "extern"].contains(&next) {
            self.mark(token);
            return index + 1;
        }
        // A const or static initializer may hold braces; only its `;` ends it.
        let at = self.header_end(index, kind == "const" || kind == "static");
        let skip = usize::from(kind == "macro_rules" && next == "!");
        let header = &self.tokens[(index + 1 + skip).min(at)..at];
        let from = self.pending.offset.unwrap_or(token.offset);
        let to = self.tokens.get(at).map_or(self.source.len(), |t| t.offset);
        let parent = self.parent();
        let test = self.pending.test || self.in_test();
        self.items.push(Item {
            kind: kind.to_string(),
            name: Self::name(kind, header),
            parent,
            line: token.line,
            start: self.pending.line.unwrap_or(token.line),
            end: token.line,
            sig: self.signature(kind, from, to),
            doc: std::mem::take(&mut self.pending.doc),
            test,
        });
        self.reset();
        self.body(at, kind, test)
    }

    /// Consume the header's end: `;` finishes the item, `{` opens its scope.
    fn body(&mut self, at: usize, kind: &str, test: bool) -> usize {
        let slot = self.items.len() - 1;
        match self.tokens.get(at) {
            Some(end) if end.text == ";" => self.items[slot].end = end.line,
            Some(_) => self.scopes.push(Scope {
                container: ["mod", "impl", "trait"].contains(&kind),
                item: Some(slot),
                test,
            }),
            None => self.items[slot].end = self.tokens.last().map_or(1, |t| t.line),
        }
        at + 1
    }

    fn parent(&self) -> String {
        let outer = self.scopes.iter().rev().find_map(|s| s.item);
        outer
            .map(|slot| &self.items[slot])
            .filter(|item| ["impl", "trait", "mod"].contains(&item.kind.as_str()))
            .map_or_else(String::new, |item| item.name.clone())
    }
}

/// Items of a source text from its tokens.
pub fn items_of<'a>(source: &'a str, tokens: &'a [Token<'a>]) -> Vec<Item> {
    let mut walker = Walker {
        source,
        tokens,
        items: Vec::new(),
        scopes: Vec::new(),
        pending: Pending::default(),
    };
    let mut index = 0;
    while index < tokens.len() {
        index = walker.step(index);
    }
    // Unclosed blocks end at the last line.
    let last = tokens.last().map_or(1, |t| t.line);
    for slot in walker.scopes.iter().filter_map(|s| s.item) {
        walker.items[slot].end = last;
    }
    walker.items
}

/// Items of a Rust source text.
pub fn items(source: &str) -> Vec<Item> {
    items_of(source, &lex(source))
}

#[cfg(test)]
#[path = "items_tests.rs"]
mod tests;
