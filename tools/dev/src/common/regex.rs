//! Small backtracking regex (Python `re` semantics for the subset the hooks use), std only.
//!
//! Supported: literals, `.`, classes (`[a-z]`, `[^x]`, `\s \w \d` inside), groups `( )` `(?: )`,
//! lookahead `(?= )` `(?! )`, backreferences `\1`, alternation, `* + ? {n} {n,} {n,m}` with lazy
//! `?`, anchors `^ $ \A \Z \b \B`, flags `i m s` (argument or leading `(?ims)`). Offsets are
//! byte offsets into the haystack, so matches slice the `&str` directly.

use super::regex_run::{self, class_escape, literal_escape};

#[derive(Debug, Clone)]
pub enum Node {
    Char(char),
    Any,
    Class(Vec<Item>, bool),
    Line(bool),
    Text(bool),
    Word(bool),
    Group(Box<Node>, Option<usize>),
    Look(Box<Node>, bool),
    Cat(Vec<Node>),
    Alt(Vec<Node>),
    Repeat(Box<Node>, usize, usize, bool),
    Back(usize),
}

#[derive(Debug, Clone)]
pub enum Item {
    Range(char, char),
    Space(bool),
    Word(bool),
    Digit(bool),
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Flags {
    pub ignore_case: bool,
    pub multiline: bool,
    pub dot_all: bool,
}

pub type Caps = Vec<Option<(usize, usize)>>;

/// A match: byte span plus capture spans (index 0 is the whole match).
pub struct Match {
    pub caps: Caps,
}

impl Match {
    pub fn start(&self) -> usize {
        self.caps[0].map_or(0, |c| c.0)
    }

    pub fn end(&self) -> usize {
        self.caps[0].map_or(0, |c| c.1)
    }

    pub fn group<'a>(&self, text: &'a str, index: usize) -> Option<&'a str> {
        self.caps
            .get(index)
            .copied()
            .flatten()
            .map(|(a, b)| &text[a..b])
    }
}

pub struct Regex {
    pub(super) node: Node,
    pub(super) groups: usize,
    pub(super) flags: Flags,
}

impl Regex {
    /// Compile a static pattern; a bad pattern is a programming error.
    pub fn new(pattern: &str, flags: &str) -> Regex {
        let mut parser = Parser {
            chars: pattern.chars().collect(),
            at: 0,
            groups: 0,
        };

        let mut set = Flags {
            ignore_case: flags.contains('i'),
            multiline: flags.contains('m'),
            dot_all: flags.contains('s'),
        };

        parser.inline_flags(&mut set);
        let node = parser.alternation();
        assert!(
            parser.at == parser.chars.len(),
            "regex: unbalanced {pattern}"
        );

        Regex {
            node,
            groups: parser.groups,
            flags: set,
        }
    }

    /// Match anchored at `pos`.
    pub fn match_at(&self, text: &str, pos: usize) -> Option<Match> {
        regex_run::run(self, text, pos)
    }

    /// First match starting at or after `from`.
    pub fn find_from(&self, text: &str, from: usize) -> Option<Match> {
        let mut pos = from;

        while pos <= text.len() {
            if let Some(found) = self.match_at(text, pos) {
                return Some(found);
            }

            pos += text[pos..].chars().next().map_or(1, char::len_utf8);
        }

        None
    }

    pub fn search(&self, text: &str) -> Option<Match> {
        self.find_from(text, 0)
    }

    pub fn is_match(&self, text: &str) -> bool {
        self.search(text).is_some()
    }

    /// Match covering the whole text.
    pub fn full_match(&self, text: &str) -> bool {
        regex_run::run_full(self, text)
    }

    /// Non-overlapping matches, like Python's `finditer`.
    pub fn find_all(&self, text: &str) -> Vec<Match> {
        let mut found = Vec::new();
        let mut from = 0;

        while let Some(item) = self.find_from(text, from) {
            from = if item.end() == item.start() {
                item.end() + text[item.end()..].chars().next().map_or(1, char::len_utf8)
            } else {
                item.end()
            };
            found.push(item);
        }

        found
    }

    /// Replace each match by `replace(match)`.
    pub fn sub(&self, text: &str, replace: impl Fn(&Match) -> String) -> String {
        let mut out = String::new();
        let mut last = 0;

        for item in self.find_all(text) {
            out.push_str(&text[last..item.start()]);
            out.push_str(&replace(&item));
            last = item.end();
        }

        out.push_str(&text[last..]);

        out
    }
}

struct Parser {
    chars: Vec<char>,
    at: usize,
    groups: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn eat(&mut self, text: &str) -> bool {
        let want: Vec<char> = text.chars().collect();

        if self.chars[self.at..].starts_with(&want) {
            self.at += want.len();

            return true;
        }

        false
    }

    fn inline_flags(&mut self, flags: &mut Flags) {
        let mut look = self.at;

        if self.chars.get(look..look + 2) != Some(&['(', '?']) {
            return;
        }

        look += 2;

        while let Some(c @ ('i' | 'm' | 's')) = self.chars.get(look).copied() {
            match c {
                'i' => flags.ignore_case = true,
                'm' => flags.multiline = true,
                _ => flags.dot_all = true,
            }

            look += 1;
        }

        if look > self.at + 2 && self.chars.get(look) == Some(&')') {
            self.at = look + 1;
        }
    }

    fn alternation(&mut self) -> Node {
        let mut branches = vec![self.concat()];

        while self.eat("|") {
            branches.push(self.concat());
        }

        if branches.len() == 1 {
            branches.remove(0)
        } else {
            Node::Alt(branches)
        }
    }

    fn concat(&mut self) -> Node {
        let mut parts = Vec::new();

        while !matches!(self.peek(), None | Some('|' | ')')) {
            let atom = self.atom();
            parts.push(self.quantified(atom));
        }

        Node::Cat(parts)
    }

    fn quantified(&mut self, atom: Node) -> Node {
        let Some((min, max)) = self.quantifier() else {
            return atom;
        };

        let lazy = self.eat("?");

        Node::Repeat(Box::new(atom), min, max, lazy)
    }

    fn quantifier(&mut self) -> Option<(usize, usize)> {
        match self.peek()? {
            '*' => self.at += 1,
            '+' => {
                self.at += 1;

                return Some((1, usize::MAX));
            }
            '?' => {
                self.at += 1;

                return Some((0, 1));
            }
            '{' => return self.braces(),
            _ => return None,
        }

        Some((0, usize::MAX))
    }

    fn braces(&mut self) -> Option<(usize, usize)> {
        let close = self.chars[self.at..].iter().position(|c| *c == '}')? + self.at;
        let body: String = self.chars[self.at + 1..close].iter().collect();

        let (low, high) = match body.split_once(',') {
            Some((a, b)) => (
                a.parse().ok()?,
                if b.is_empty() {
                    usize::MAX
                } else {
                    b.parse().ok()?
                },
            ),
            None => (body.parse().ok()?, body.parse().ok()?),
        };

        self.at = close + 1;

        Some((low, high))
    }

    fn atom(&mut self) -> Node {
        let c = self.chars[self.at];
        self.at += 1;

        match c {
            '(' => self.group(),
            '[' => self.class(),
            '.' => Node::Any,
            '^' => Node::Line(true),
            '$' => Node::Line(false),
            '\\' => self.escape(),
            other => Node::Char(other),
        }
    }

    fn group(&mut self) -> Node {
        let node = if self.eat("?:") {
            Node::Group(Box::new(self.alternation()), None)
        } else if self.eat("?=") {
            Node::Look(Box::new(self.alternation()), false)
        } else if self.eat("?!") {
            Node::Look(Box::new(self.alternation()), true)
        } else {
            self.groups += 1;
            let index = self.groups;
            Node::Group(Box::new(self.alternation()), Some(index))
        };
        assert!(self.eat(")"), "regex: missing )");

        node
    }

    fn escape(&mut self) -> Node {
        let c = self.chars[self.at];
        self.at += 1;

        match c {
            's' | 'S' | 'w' | 'W' | 'd' | 'D' => Node::Class(vec![class_escape(c)], false),
            'b' => Node::Word(true),
            'B' => Node::Word(false),
            'A' => Node::Text(true),
            'Z' => Node::Text(false),
            '1'..='9' => Node::Back(c as usize - '0' as usize),
            other => Node::Char(literal_escape(other)),
        }
    }

    fn class(&mut self) -> Node {
        let negated = self.eat("^");
        let mut items = Vec::new();

        let mut first = true;

        while first || self.peek() != Some(']') {
            first = false;
            let low = self.class_char(&mut items);
            let Some(low) = low else { continue };

            if self.peek() == Some('-') && self.chars.get(self.at + 1) != Some(&']') {
                self.at += 1;

                match self.class_char(&mut items) {
                    Some(high) => items.push(Item::Range(low, high)),
                    None => items.extend([Item::Range(low, low), Item::Range('-', '-')]),
                }
            } else {
                items.push(Item::Range(low, low));
            }
        }

        self.at += 1;

        Node::Class(items, negated)
    }

    /// One class character; a `\s`-style escape is pushed to `items` and yields None.
    fn class_char(&mut self, items: &mut Vec<Item>) -> Option<char> {
        let c = self.chars[self.at];
        self.at += 1;

        if c != '\\' {
            return Some(c);
        }

        let e = self.chars[self.at];
        self.at += 1;

        if "sSwWdD".contains(e) {
            items.push(class_escape(e));

            return None;
        }

        Some(literal_escape(e))
    }
}
