//! Brace-scoped item walker over Rust tokens.
//!
//! Not a full parser: items are recognised only directly inside a file, `mod`, `impl`, `trait` or
//! `extern` block, so code inside function bodies never yields symbols. `start` includes the
//! item's docs and attributes, `end` is the line of its closing `}` or `;`.

use super::ctx_rust::{Kind, Token};

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: String,
    pub name: String,
    pub parent: String,
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub sig: String,
    pub doc: String,
    pub test: bool,
}

const ITEM_KINDS: &[&str] = &[
    "fn", "struct", "enum", "trait", "impl", "mod", "const", "static", "type", "union",
];
const CONTAINERS: &[&str] = &["file", "mod", "impl", "trait", "extern"];
const MODIFIERS: &[&str] = &[
    "pub", "unsafe", "async", "const", "extern", "default", "crate", "super", "in",
];

/// Self type of an impl header (the tokens after `impl`).
fn impl_name(header: &[Token]) -> String {
    let (mut angle, mut words) = (0, Vec::new());

    for token in header {
        match token.value.as_str() {
            "<" => angle += 1,
            ">" => angle -= 1,
            value if angle == 0 && token.kind == Kind::Id => match value {
                "for" => {}
                "where" => break,
                "dyn" | "mut" | "const" | "unsafe" => {}
                _ => words.push(value.to_string()),
            },
            _ => {}
        }
    }

    words.last().cloned().unwrap_or_else(|| "?".to_string())
}

struct Scope {
    kind: &'static str,
    slot: Option<usize>,
    test: bool,
}

struct Walker<'a> {
    text: &'a str,
    items: Vec<Item>,
    scopes: Vec<Scope>,
    lead: Option<usize>,
    lead_line: Option<usize>,
    doc: Option<String>,
    test: bool,
}

impl Walker<'_> {
    fn reset(&mut self) {
        self.lead = None;
        self.lead_line = None;
        self.doc = None;
        self.test = false;
    }

    fn container(&self) -> bool {
        self.scopes
            .last()
            .is_some_and(|scope| CONTAINERS.contains(&scope.kind))
    }

    fn mark(&mut self, line: usize) {
        self.lead_line.get_or_insert(line);
    }

    fn step(&mut self, tokens: &[Token], index: usize) -> usize {
        let token = &tokens[index];
        let value = token.value.as_str();

        if value == "{" {
            let back = &tokens[index.saturating_sub(2)..index];
            let foreign = self.container() && back.iter().any(|t| t.value == "extern");
            let test = self.scopes.last().is_some_and(|s| s.test);
            let kind = if foreign { "extern" } else { "block" };
            self.scopes.push(Scope {
                kind,
                slot: None,
                test,
            });
            self.reset();
            return index + 1;
        }

        if value == "}" {
            if self.scopes.len() > 1
                && let Some(scope) = self.scopes.pop()
                && let Some(slot) = scope.slot
            {
                self.items[slot].end = token.line;
            }

            self.reset();
            return index + 1;
        }

        if !self.container() {
            return index + 1;
        }

        if token.kind == Kind::Doc {
            if !value.starts_with("//!") {
                self.mark(token.line);

                if value.starts_with("///") && self.doc.is_none() {
                    self.doc = Some(value[3..].trim().to_string());
                }
            }

            return index + 1;
        }

        if value == "#" {
            return self.attribute(tokens, index);
        }

        if value == ";" {
            self.reset();
            return index + 1;
        }

        let id = token.kind == Kind::Id;

        if id && (ITEM_KINDS.contains(&value) || value == "macro_rules") {
            return self.item(tokens, index);
        }

        if (id && MODIFIERS.contains(&value)) || (value == "(" && self.lead.is_some()) {
            if self.lead.is_none() {
                self.lead = Some(token.offset);
                self.mark(token.line);
            }

            return if value == "(" {
                skip_group(tokens, index)
            } else {
                index + 1
            };
        }

        index + 1
    }

    fn attribute(&mut self, tokens: &[Token], index: usize) -> usize {
        self.mark(tokens[index].line);
        let bang = usize::from(tokens.get(index + 1).is_some_and(|t| t.value == "!"));
        let end = skip_group(tokens, index + 1 + bang);
        let mut words: Vec<&str> = tokens[index..end]
            .iter()
            .filter(|t| t.kind == Kind::Id)
            .map(|t| t.value.as_str())
            .collect();
        words.sort_unstable();
        words.dedup();

        if words.contains(&"test") && (words.contains(&"cfg") || words.len() <= 2) {
            self.test = true;
        }

        end
    }

    fn item(&mut self, tokens: &[Token], index: usize) -> usize {
        let kind = tokens[index].value.as_str();
        let line = tokens[index].line;

        if kind == "const"
            && tokens
                .get(index + 1)
                .is_some_and(|t| ["fn", "unsafe", "async", "extern"].contains(&t.value.as_str()))
        {
            self.lead.get_or_insert(tokens[index].offset);
            self.mark(line);
            return index + 1;
        }

        let start_offset = self.lead.unwrap_or(tokens[index].offset);
        let (mut at, mut nest) = (index + 1, 0_i32);
        // A const/static initializer may hold braces; only its `;` ends the item.
        let wide = kind == "const" || kind == "static";

        if kind == "macro_rules" && tokens.get(at).is_some_and(|t| t.value == "!") {
            at += 1;
        }

        while at < tokens.len() {
            let value = tokens[at].value.as_str();

            if matches!(value, "(" | "[") || (wide && value == "{") {
                nest += 1;
            } else if matches!(value, ")" | "]") || (wide && value == "}") {
                nest -= 1;
            } else if nest == 0 && (value == "{" || value == ";") {
                break;
            }

            at += 1;
        }

        let header = &tokens[index + 1..at];

        let name = if kind == "impl" {
            impl_name(header)
        } else {
            header
                .iter()
                .find(|t| {
                    t.kind == Kind::Id && !["fn", "unsafe", "async"].contains(&t.value.as_str())
                })
                .map_or_else(|| "?".to_string(), |t| t.value.clone())
        };
        let end_offset = tokens.get(at).map_or(self.text.len(), |t| t.offset);
        let mut sig = self.text[start_offset..end_offset]
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");

        if ["const", "static", "type"].contains(&kind)
            && let Some((head, _)) = sig.split_once(" = ")
        {
            sig = head.to_string();
        }

        let test = self.test || self.scopes.last().is_some_and(|s| s.test);
        let record = Item {
            kind: kind.to_string(),
            name,
            parent: self.parent_name(),
            line,
            start: self.lead_line.unwrap_or(line),
            end: line,
            sig: sig.chars().take(200).collect(),
            doc: self.doc.clone().unwrap_or_default(),
            test,
        };

        self.items.push(record);
        let slot = self.items.len() - 1;
        self.reset();

        if at >= tokens.len() {
            return at;
        }

        if tokens[at].value == ";" {
            self.items[slot].end = tokens[at].line;
            return at + 1;
        }

        let scope = CONTAINERS
            .iter()
            .find(|c| **c == kind && **c != "file")
            .copied()
            .unwrap_or("body");
        self.scopes.push(Scope {
            kind: scope,
            slot: Some(slot),
            test,
        });

        at + 1
    }

    fn parent_name(&self) -> String {
        for scope in self.scopes.iter().rev() {
            if let Some(slot) = scope.slot {
                let item = &self.items[slot];

                return if ["impl", "trait", "mod"].contains(&item.kind.as_str()) {
                    item.name.clone()
                } else {
                    String::new()
                };
            }
        }

        String::new()
    }
}

/// Index after the bracket group starting at `index` (no-op if not an opener).
fn skip_group(tokens: &[Token], index: usize) -> usize {
    if index >= tokens.len() || !matches!(tokens[index].value.as_str(), "(" | "[") {
        return index;
    }

    let mut depth = 0;

    for (at, token) in tokens.iter().enumerate().skip(index) {
        match token.value.as_str() {
            "(" | "[" => depth += 1,
            ")" | "]" => {
                depth -= 1;

                if depth == 0 {
                    return at + 1;
                }
            }
            _ => {}
        }
    }

    tokens.len()
}

/// Items of a Rust source text, from `lex(text)`.
pub fn items(text: &str, tokens: &[Token]) -> Vec<Item> {
    let mut walker = Walker {
        text,
        items: Vec::new(),
        scopes: vec![Scope {
            kind: "file",
            slot: None,
            test: false,
        }],
        lead: None,
        lead_line: None,
        doc: None,
        test: false,
    };

    let mut index = 0;

    while index < tokens.len() {
        index = walker.step(tokens, index);
    }

    walker.items
}

#[cfg(test)]
pub fn rust_items(text: &str) -> Vec<Item> {
    items(text, &super::ctx_rust::lex(text))
}
