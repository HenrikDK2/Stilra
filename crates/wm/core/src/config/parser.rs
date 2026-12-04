use super::{App, Combo, Config, Layout, PassRule, action, command_words};
use crate::layout::Gaps;
use std::collections::{BTreeMap, BTreeSet};

mod blocks;
mod diagnostics;
mod effects;
mod wallpaper;

fn output(key: Word<'_>, value: Word<'_>, c: &mut Config, errors: &mut Vec<Diagnostic>) {
    if key.text != "reference-white" {
        errors.push(key.unknown(SETTING, &["reference-white"]));
        return;
    }
    match value.text.parse() {
        Ok(n @ 80..=1000) => c.reference_white = Some(n),
        _ => errors.push(value.error("Enter reference white in nits.", "80 to 1000")),
    }
}
pub use diagnostics::Diagnostic;
use diagnostics::*;
const TOP: &[&str] = &[
    "terminal",
    "launcher",
    "layout",
    "keybinds",
    "app",
    "gaps",
    "wallpaper",
    "window",
    "output",
];
const BLOCK_NAMES: &[&str] = &[
    "layout",
    "app",
    "keybinds",
    "gaps",
    "wallpaper",
    "window",
    "output",
];
const LAYOUT: &[&str] = &["columns", "fill", "extra", "empty"];
const WINDOW: &[&str] = &["opacity", "blur", "frost"];
const APP: &[&str] = &[
    "global-keys",
    "exclusive-keys",
    "start",
    "delay",
    "workspace",
    "silent",
    "floating",
    "opacity",
    "blur",
    "frost",
];
const ACTIONS: &[&str] = &[
    "terminal",
    "launcher",
    "focus",
    "move",
    "float",
    "fullscreen",
    "layout",
    "workspace",
    "send",
    "close",
    "exit",
    "none",
];

fn combo(word: Word, modifier: u32) -> Result<Combo, Diagnostic> {
    Combo::parse(word.text, modifier).ok_or_else(|| {
        let mut parts = word.text.split('+').peekable();
        let mut mods = BTreeSet::new();
        while let Some(p) = parts.next() {
            if parts.peek().is_none() {
                let mut names: Vec<String> = [
                    "Return",
                    "Enter",
                    "Space",
                    "Tab",
                    "Escape",
                    "Esc",
                    "Backspace",
                    "Up",
                    "Down",
                    "Left",
                    "Right",
                ]
                .into_iter()
                .map(String::from)
                .collect();
                names.extend((1..=24).map(|i| format!("F{i}")));
                let mut d = word
                    .part(p)
                    .unknown(KEY, &names.iter().map(String::as_str).collect::<Vec<_>>());
                d.expected = KEY_NAME.into();
                return d;
            }
            let mut name = p.to_ascii_lowercase();
            if name == "mod" {
                name = if modifier == super::ALT {
                    "alt"
                } else {
                    "super"
                }
                .into();
            }
            if !mods.insert(name) {
                return word.part(p).problem(DUP_MOD);
            }
            if !["mod", "super", "alt", "shift", "ctrl"].contains(&p.to_ascii_lowercase().as_str())
            {
                return word
                    .part(p)
                    .unknown(MODIFIER, &["Mod", "Super", "Alt", "Shift", "Ctrl"]);
            }
        }
        unreachable!("split always includes a final key")
    })
}
struct Block<'a> {
    gaps: Gaps,
    kind: &'a str,
    label: Word<'a>,
    fields: BTreeMap<&'a str, Word<'a>>,
    seen_keys: BTreeSet<Combo>,
    entries: usize,
    suggested_columns: bool,
}
fn uncomment(line: &str) -> &str {
    let mut quoted = false;
    let mut chars = line.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' if matches!(chars.peek(), Some((_, '"' | '\\'))) => {
                chars.next();
            }
            '#' if !quoted => return &line[..i],
            _ => {}
        }
    }
    line
}

pub(super) fn parse(source: &str, modifier: u32) -> Result<Config, Vec<Diagnostic>> {
    let mut c = Config::default();
    let mut errors = Vec::new();
    let mut block: Option<Block> = None;
    let mut parent: Option<Block> = None;
    let mut seen = BTreeSet::new();
    for (i, source) in source.lines().enumerate() {
        let color = block.as_ref().is_some_and(|b| b.kind == "wallpaper")
            && source
                .split_once('=')
                .is_some_and(|(key, _)| key.trim() == "color");
        let start = if color {
            let value = source.split_once('=').unwrap().1.trim_start();
            source.len() - value.len() + usize::from(value.starts_with('#'))
        } else {
            0
        };
        let end = start + uncomment(&source[start..]).len();
        let text = source[..end].trim();
        if text.is_empty() {
            continue;
        }
        let word = Word {
            line: Line {
                number: i + 1,
                source,
            },
            text,
        };
        if text == "}" {
            if let Some(b) = block.take() {
                if let Some(mut layout) = parent.take() {
                    layout.gaps = b.gaps;
                    block = Some(layout);
                } else {
                    b.finish(&mut c, &mut errors)
                }
            } else {
                errors.push(word.problem(STRAY_CLOSE));
            }
            continue;
        }
        let first = text
            .split(|c: char| c.is_whitespace() || c == '=' || c == '{')
            .next()
            .unwrap();
        if !text.contains('=')
            && let Some(header) = text
                .strip_suffix('}')
                .unwrap_or(text)
                .trim_end()
                .strip_suffix('{')
        {
            if first == "gaps" && block.as_ref().is_some_and(|b| b.kind == "layout") {
                parent = block.take();
            } else if let Some(b) = block.take() {
                parent = None;
                errors.push(b.label.problem(UNCLOSED_BLOCK));
                b.finish(&mut c, &mut errors)
            }
            let mut parts = header.split_whitespace();
            let kind = parts.next();
            let name = parts.next();
            let label = word.part(name.unwrap_or(first));
            match (kind, name, parts.next()) {
                (Some("keybinds" | "gaps" | "wallpaper" | "window" | "output"), None, None)
                | (Some("layout" | "app"), Some(_), None) => {}
                (Some(kind), _, _) if BLOCK_NAMES.contains(&kind) => {
                    errors.push(word.problem(HEADER))
                }
                _ => errors.push(word.part(first).unknown(BLOCK, BLOCK_NAMES)),
            }
            if !seen.insert((parent.as_ref().map(|b| b.label.text), first, label.text)) {
                errors.push(label.duplicate_block());
            }
            if first == "app" && label.text.trim_matches('*').contains('*') {
                errors.push(label.problem(WILDCARD));
            }
            let b = Block {
                gaps: Gaps::default(),
                kind: first,
                label,
                fields: Default::default(),
                seen_keys: Default::default(),
                entries: 0,
                suggested_columns: false,
            };
            if text.ends_with('}') && parent.is_some() {
                block = parent.take();
            } else if text.ends_with('}') {
                b.finish(&mut c, &mut errors)
            } else {
                block = Some(b)
            }
            continue;
        }
        let skip = if block.as_ref().is_some_and(|b| b.kind == "keybinds") {
            text.find('=')
                .filter(|&i| i == 0 || text[..i].ends_with('+'))
                .map_or(0, |i| i + 1)
        } else {
            0
        };
        let Some(i) = text[skip..].find('=').map(|i| i + skip) else {
            errors.push(word.part(first).problem(MISSING_EQUALS));
            continue;
        };
        let key = word.part(text[..i].trim());
        let value = word.part(text[i + 1..].trim());
        if value.text.is_empty() {
            errors.push(key.problem(MISSING_VALUE));
            continue;
        }
        if let Some(b) = block.as_mut() {
            if b.kind == "layout" && !LAYOUT.contains(&key.text) {
                let d = key.unknown(SETTING, LAYOUT);
                b.suggested_columns |= d.suggestion.as_deref() == Some("columns");
                errors.push(d);
                continue;
            }
            if matches!(
                b.kind,
                "layout" | "app" | "gaps" | "wallpaper" | "window" | "output"
            ) && b.fields.insert(key.text, value).is_some()
            {
                errors.push(key.problem(DUP_SETTING));
            }
            b.entry(key, value, &mut c, modifier, &mut errors);
        } else {
            if matches!(key.text, "terminal" | "launcher")
                && let Err(msg) = command_words(value.text)
            {
                errors.push(value.error(msg, "a command with optional arguments"));
                continue;
            }
            match key.text {
                "terminal" => c.terminal = Some(value.text.into()),
                "launcher" => c.launcher = Some(value.text.into()),
                _ => errors.push(key.unknown(SETTING, TOP)),
            }
        }
    }
    if let Some(b) = block {
        errors.push(b.label.problem(UNCLOSED_EOF));
        b.finish(&mut c, &mut errors)
    }
    errors.sort_by_key(|d| (d.line, d.column));
    if errors.is_empty() {
        Ok(c)
    } else {
        Err(errors)
    }
}
