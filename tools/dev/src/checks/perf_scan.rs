//! Lexical scan for the perf check: code with comments and literals blanked, and the loop frame
//! (`for`, `while`, `loop` or an iterator closure) that encloses every byte.

use super::perf_names::{assigned, borrowed, idents, mutated};
use crate::ops::ctx_rust::{Kind, lex_each};
use std::collections::BTreeSet;

/// A compiled-once regex from a literal pattern.
macro_rules! re {
    ($pattern:expr) => {{
        static CELL: std::sync::OnceLock<regex_lite::Regex> = std::sync::OnceLock::new();
        CELL.get_or_init(|| regex_lite::Regex::new($pattern).expect("valid pattern"))
    }};
}
pub(crate) use re;

const CLOSURE_LOOPS: [&str; 17] = [
    "retain",
    "retain_mut",
    "for_each",
    "map",
    "filter",
    "filter_map",
    "flat_map",
    "any",
    "all",
    "find_map",
    "position",
    "fold",
    "take_while",
    "skip_while",
    "inspect",
    "max_by_key",
    "min_by_key",
];
const ALWAYS_LOOPS: [&str; 3] = ["retain", "retain_mut", "for_each"];
const ITER_SOURCES: [&str; 17] = [
    ".iter(",
    ".into_iter(",
    ".iter_mut(",
    ".lines(",
    ".chars(",
    ".bytes(",
    ".keys(",
    ".values(",
    ".drain(",
    ".windows(",
    ".chunks(",
    ".split",
    ".flatten(",
    ".enumerate(",
    ".zip(",
    ".rev(",
    "..",
];

const NONE: u32 = u32::MAX;

pub struct Frame {
    /// Names the loop binds: pattern, closure parameters and `let`s inside it.
    pub bound: BTreeSet<String>,
    /// Names assigned or mutated while the loop runs.
    pub varying: BTreeSet<String>,
    pub parent: Option<usize>,
    /// First line of the statement that opens the loop.
    pub header: usize,
    pub end: usize,
}

pub struct Scan<'a> {
    pub raw: Vec<&'a str>,
    pub code: Vec<String>,
    /// Innermost frame per line and byte.
    pub frame: Vec<Vec<u32>>,
    /// First line of the statement each line belongs to.
    pub stmt: Vec<usize>,
    pub frames: Vec<Frame>,
    /// First line of `#[cfg(test)]` code; everything from there is skipped.
    pub test_from: usize,
}

/// Source with comments and literals blanked; names inside `{name}` placeholders stay visible.
fn blank(source: &str) -> String {
    let mut bytes = source.as_bytes().to_vec();
    lex_each(source, |kind, start, end| {
        if !matches!(kind, Kind::Cmt | Kind::Doc | Kind::Str | Kind::Chr) {
            return;
        }
        let token = &source.as_bytes()[start..end];
        let mut names = Vec::new();
        if kind == Kind::Str {
            for (i, _) in token.iter().enumerate().filter(|&(_, &b)| b == b'{') {
                let name = &token[i + 1..];
                if name
                    .first()
                    .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
                {
                    let len = name
                        .iter()
                        .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
                        .count();
                    names.push(start + i + 1..start + i + 1 + len);
                }
            }
        }
        for byte in &mut bytes[start..end] {
            if *byte != b'\n' {
                *byte = b' ';
            }
        }
        for range in names {
            bytes[range.clone()].copy_from_slice(&source.as_bytes()[range]);
        }
    });
    String::from_utf8(bytes).unwrap_or_default()
}

/// Names bound by a loop head (`for PAT in`, `while let PAT =`), or None when it is no loop.
fn loop_names(head: &str) -> Option<Vec<String>> {
    let mut head = head.trim_start();
    if head.starts_with('\'') {
        head = head.split_once(':')?.1.trim_start();
    }
    if let Some(rest) = head.strip_prefix("for ") {
        let (pattern, source) = rest.split_once(" in ")?;
        // An array literal is a fixed handful of turns, not a data-sized loop.
        return (!source.trim_start().starts_with('[')).then(|| idents(pattern));
    }
    if let Some(rest) = head.strip_prefix("while ") {
        let pattern = rest.strip_prefix("let ").and_then(|r| r.split('=').next());
        return Some(pattern.map(idents).unwrap_or_default());
    }
    (head.trim_end() == "loop").then(Vec::new)
}

/// Closure parameters when `head` ends in `.adapter(` and `rest` starts a closure.
fn closure_names(head: &str, rest: &str) -> Option<Vec<String>> {
    let rest_trim = rest.trim_start();
    if !(rest_trim.starts_with('|') || rest_trim.starts_with("move")) {
        return None;
    }
    let before = head.strip_suffix('(')?;
    let name = &before[before
        .rfind(|c: char| !(c.is_alphanumeric() || c == '_'))
        .map_or(0, |i| i + 1)..];
    if name.is_empty() || !before[..before.len() - name.len()].ends_with('.') {
        return None;
    }
    let params = re!(r"^\s*(?:move\s+)?\|([^|]*)\|").captures(rest)?;
    let iterates = ALWAYS_LOOPS.contains(&name) || ITER_SOURCES.iter().any(|s| head.contains(s));
    (CLOSURE_LOOPS.contains(&name) && iterates).then(|| idents(&params[1]))
}

#[derive(Default)]
struct State {
    delims: Vec<Option<usize>>,
    active: Vec<usize>,
    head: String,
    head_line: usize,
    head_depth: usize,
}

impl Scan<'_> {
    fn open(&mut self, st: &mut State, names: Vec<String>) -> Option<usize> {
        let parent = st.active.last().copied();
        let id = self.frames.len();
        self.frames.push(Frame {
            bound: names.into_iter().collect(),
            varying: BTreeSet::new(),
            parent,
            header: st.head_line,
            end: usize::MAX,
        });
        st.active.push(id);
        Some(id)
    }

    fn chain(&self, mut id: Option<usize>) -> Vec<usize> {
        let mut ids = Vec::new();
        while let Some(current) = id {
            ids.push(current);
            id = self.frames[current].parent;
        }
        ids
    }

    fn walk(&mut self, n: usize, st: &mut State) {
        let line = std::mem::take(&mut self.code[n]);
        let mut ctx: Vec<u32> = Vec::new();
        let mut started = false;
        for (i, c) in line.char_indices() {
            if let Some(&id) = st.active.last() {
                if ctx.is_empty() {
                    ctx.resize(line.len() + 1, NONE);
                }
                ctx[i] = id as u32;
            }
            if !c.is_whitespace() && !started {
                started = true;
                if st.head.trim().is_empty() {
                    st.head.clear();
                    (st.head_line, st.head_depth) = (n, st.delims.len());
                }
                self.stmt[n] = st.head_line;
            }
            match c {
                '(' | '[' => {
                    st.head.push(c);
                    let names = if c == '(' {
                        closure_names(&st.head, &line[i + 1..])
                    } else {
                        None
                    };
                    let id = names.and_then(|names| self.open(st, names));
                    st.delims.push(id);
                }
                '{' => {
                    let names = loop_names(&st.head).filter(|_| st.delims.len() == st.head_depth);
                    let id = names.and_then(|names| self.open(st, names));
                    if id.is_some() || st.delims.len() <= st.head_depth {
                        st.head.clear();
                    } else {
                        st.head.push(c);
                    }
                    st.delims.push(id);
                }
                ')' | ']' | '}' => {
                    if let Some(Some(id)) = st.delims.pop() {
                        self.frames[id].end = n;
                        st.active.pop();
                    }
                    if c == '}' && st.delims.len() <= st.head_depth {
                        st.head.clear();
                    } else {
                        st.head.push(c);
                    }
                }
                ';' if st.delims.len() <= st.head_depth => st.head.clear(),
                _ => st.head.push(c),
            }
        }
        st.head.push(' ');
        if !ctx.is_empty() {
            self.frame[n] = ctx;
            self.names(n, &line);
        }
        self.code[n] = line;
    }

    /// Records `let` bindings, match-arm bindings and mutated names of line `n`.
    fn names(&mut self, n: usize, line: &str) {
        let at = |col: usize| {
            self.frame[n]
                .get(col)
                .copied()
                .filter(|&id| id != NONE)
                .map(|id| id as usize)
        };
        let mut bound = Vec::new();
        if line.contains("let") {
            for found in re!(r"\blet\s+([^=;]+?)\s*(?::[^=]*)?=").captures_iter(line) {
                bound.push((at(found.get(0).map_or(0, |m| m.start())), idents(&found[1])));
            }
        }
        if let Some(arrow) = line.find("=>") {
            bound.push((at(arrow), idents(&line[..arrow])));
        }
        let mut varying = Vec::new();
        let mut note = |found: Vec<(usize, &str)>| {
            varying.extend(
                found
                    .into_iter()
                    .map(|(col, name)| (at(col), name.to_string())),
            );
        };
        if line.contains('=') {
            note(assigned(line));
        }
        if line.contains("&mut") {
            note(borrowed(line));
        }
        if line.contains('(') {
            note(mutated(line));
        }
        for (id, names) in bound {
            if let Some(id) = id {
                self.frames[id].bound.extend(names);
            }
        }
        for (id, name) in varying {
            for frame in self.chain(id) {
                let root = name.split('.').next().unwrap_or(&name).to_string();
                self.frames[frame].varying.extend([name.clone(), root]);
            }
        }
    }
}

pub fn scan(source: &str) -> Scan<'_> {
    let code: Vec<String> = blank(source).lines().map(str::to_string).collect();
    let raw: Vec<&str> = source.lines().collect();
    let test_from = raw
        .iter()
        .position(|l| l.trim() == "#[cfg(test)]")
        .unwrap_or(raw.len());
    let mut scan = Scan {
        frame: vec![Vec::new(); code.len()],
        stmt: (0..code.len()).collect(),
        frames: Vec::new(),
        raw,
        code,
        test_from,
    };
    let mut state = State::default();
    for n in 0..scan.code.len() {
        scan.walk(n, &mut state);
    }
    scan
}
