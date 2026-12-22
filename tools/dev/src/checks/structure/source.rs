//! What one Rust source says about module structure, read from its tokens. Items under a test
//! `cfg` are left out.

use crate::common::rustlex::{Kind, lex_each};
use std::collections::BTreeMap;

pub(super) struct Source<'a> {
    /// The files that `#[path]` attributes of modules name.
    pub paths: Vec<&'a str>,
    /// Names that follow `crate::` (0) or a run of that many `super::`, relative to the module
    /// that holds them: inline modules are already subtracted.
    names: Vec<(usize, &'a str)>,
}

impl<'a> Source<'a> {
    pub fn parse(text: &'a str) -> Self {
        let mut tokens = Vec::new();
        lex_each(text, |kind, start, end| {
            if !matches!(kind, Kind::Cmt | Kind::Doc) {
                tokens.push(&text[start..end]);
            }
        });
        let mut reader = Reader {
            tokens,
            at: 0,
            depth: 0,
            inline: Vec::new(),
        };
        let mut source = Self {
            paths: Vec::new(),
            names: Vec::new(),
        };

        while reader.at < reader.tokens.len() {
            reader.step(&mut source);
        }

        source
    }

    /// The first name of every path that starts at the crate root, for a file whose module is
    /// `depth` levels below it.
    pub fn names_from_root(&self, depth: usize) -> impl Iterator<Item = &'a str> {
        self.names
            .iter()
            .filter(move |(supers, _)| *supers == 0 || *supers == depth)
            .map(|(_, name)| *name)
    }
}

struct Reader<'a> {
    tokens: Vec<&'a str>,
    at: usize,
    /// Open brackets of any kind.
    depth: usize,
    /// The depth inside each open inline module.
    inline: Vec<usize>,
}

impl<'a> Reader<'a> {
    fn peek(&self, ahead: usize) -> &'a str {
        self.tokens.get(self.at + ahead).copied().unwrap_or("")
    }

    fn step(&mut self, source: &mut Source<'a>) {
        match self.peek(0) {
            "#" => return self.attributes(source),
            "mod" if self.peek(2) == "{" => self.inline.push(self.depth + 1),
            "crate" if self.peek(1) == "::" => self.names(2, 0, source),
            "super" if self.at == 0 || self.tokens[self.at - 1] != "::" => self.supers(source),
            _ => {}
        }

        self.bracket();
        self.at += 1;
    }

    /// Follow the bracket at the cursor, if there is one.
    fn bracket(&mut self) {
        match self.peek(0) {
            "{" | "(" | "[" => self.depth += 1,
            "}" | ")" | "]" => {
                if self.inline.last() == Some(&self.depth) {
                    self.inline.pop();
                }

                self.depth = self.depth.saturating_sub(1);
            }
            _ => {}
        }
    }

    /// A run of `super::` that leaves the inline modules around it.
    fn supers(&self, source: &mut Source<'a>) {
        let mut run = 1;

        while self.peek(2 * run) == "super" {
            run += 1;
        }

        if run > self.inline.len() {
            self.names(2 * run, run - self.inline.len(), source);
        }
    }

    /// Record the name `ahead` of the cursor, or each first name of the group there.
    fn names(&self, ahead: usize, supers: usize, source: &mut Source<'a>) {
        if self.peek(ahead) != "{" {
            source.names.push((supers, self.peek(ahead)));
            return;
        }

        let (mut depth, mut first) = (0, false);

        for token in &self.tokens[self.at + ahead..] {
            match *token {
                "{" => {
                    depth += 1;
                    first = depth == 1;
                }
                "}" => {
                    depth -= 1;

                    if depth == 0 {
                        return;
                    }
                }
                "," => first = depth == 1,
                name if first => {
                    source.names.push((supers, name));
                    first = false;
                }
                _ => {}
            }
        }
    }

    /// Read the attributes at the cursor: skip the item when it is only built for tests, and note
    /// the file of a `#[path]` module.
    fn attributes(&mut self, source: &mut Source<'a>) {
        let (mut test, mut path) = (false, None);

        while self.peek(0) == "#" {
            let start = self.at;
            self.at += 1 + usize::from(self.peek(1) == "!");
            self.skip_group();
            let attribute = &self.tokens[start..self.at];
            test |= only_for_tests(attribute);
            path = path.or_else(|| path_value(attribute));
        }

        if test {
            self.skip_item();
        } else {
            source.paths.extend(path);
        }
    }

    /// Move past the bracket group at the cursor.
    fn skip_group(&mut self) {
        let outside = self.depth;
        self.bracket();
        self.at += 1;

        while self.depth > outside && self.at < self.tokens.len() {
            self.bracket();
            self.at += 1;
        }
    }

    /// Move past an item, statement, field or variant.
    fn skip_item(&mut self) {
        while self.at < self.tokens.len() {
            match self.peek(0) {
                "}" | ")" | "]" => return,
                "{" => return self.skip_group(),
                "(" | "[" => self.skip_group(),
                ";" | "," => {
                    self.at += 1;
                    return;
                }
                _ => self.at += 1,
            }
        }
    }
}

/// `#[cfg(test)]`, `#[cfg(feature = "unit-tests")]` or an `any` or `all` with one of them.
fn only_for_tests(attribute: &[&str]) -> bool {
    attribute.get(2) == Some(&"cfg")
        && !attribute.contains(&"not")
        && attribute
            .iter()
            .any(|token| matches!(*token, "test" | "\"unit-tests\""))
}

/// The value of `path` in `#[path = "..."]` or `#[cfg_attr(..., path = "...")]`.
fn path_value<'a>(attribute: &[&'a str]) -> Option<&'a str> {
    if !matches!(attribute.get(2), Some(&"path" | &"cfg_attr")) {
        return None;
    }

    attribute
        .windows(3)
        .find(|tokens| tokens[..2] == ["path", "="])
        .map(|tokens| tokens[2].trim_matches('"'))
}

/// The names that the `use` lines of the crate root bring in, with the module each comes from.
pub(super) fn imports(text: &str) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    let mut top: Option<&str> = None;
    let mut last = "";
    let mut starts = false;
    lex_each(text, |kind, start, end| {
        let token = &text[start..end];

        if matches!(kind, Kind::Cmt | Kind::Doc) {
            return;
        }

        if starts {
            top = Some(token);
        } else if let Some(module) = top
            && matches!(token, "," | "}" | ";")
            && last != "}"
        {
            found.insert(last.to_string(), module.to_string());
        }

        starts = token == "use";
        last = token;

        if token == ";" {
            top = None;
        }
    });

    found
}
