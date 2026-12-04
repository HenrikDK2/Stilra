use super::{Combo, Config, Layout, PassRule, action};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug)]
pub struct Diagnostic {
    pub line: usize,
    pub column: usize,
    pub width: usize,
    pub source: String,
    pub message: String,
    pub expected: String,
    pub suggestion: Option<String>,
}
impl Diagnostic {
    pub fn format(&self, file: &str) -> String {
        let suggestion = self
            .suggestion
            .as_ref()
            .map(|s| format!("\ndid you mean '{s}'?"))
            .unwrap_or_default();
        format!(
            "{file}:{}:{}: {}\n{}\n{}{}\nexpected {}{suggestion}",
            self.line,
            self.column,
            self.message,
            self.source,
            " ".repeat(self.column - 1),
            "^".repeat(self.width),
            self.expected
        )
    }
}

#[derive(Clone, Copy)]
struct Line<'a> {
    number: usize,
    source: &'a str,
}
#[derive(Clone, Copy)]
struct Word<'a> {
    line: Line<'a>,
    text: &'a str,
}
impl<'a> Word<'a> {
    fn part(self, text: &'a str) -> Self {
        Self { text, ..self }
    }
    fn error(self, message: impl Into<String>, expected: impl Into<String>) -> Diagnostic {
        let offset = self.text.as_ptr() as usize - self.line.source.as_ptr() as usize;
        Diagnostic {
            line: self.line.number,
            column: self.line.source[..offset].chars().count() + 1,
            width: self.text.chars().count().max(1),
            source: self.line.source.to_owned(),
            message: message.into(),
            expected: expected.into(),
            suggestion: None,
        }
    }
    fn unknown(self, kind: &str, names: &[&str]) -> Diagnostic {
        let mut d = self.error(format!("'{}' is not {kind}.", self.text), names.join(", "));
        d.suggestion = names
            .iter()
            .map(|n| {
                (
                    distance(&self.text.to_ascii_lowercase(), &n.to_ascii_lowercase()),
                    n,
                )
            })
            .filter(|(dist, n)| *dist <= 2 && *dist < n.len())
            .min_by_key(|(dist, _)| *dist)
            .map(|(_, n)| n.to_string());
        d
    }
}
fn distance(a: &str, b: &str) -> usize {
    let mut row: Vec<_> = (0..=b.len()).collect();
    for x in a.bytes() {
        let mut prev = row[0];
        row[0] += 1;
        for (i, y) in b.bytes().enumerate() {
            let old = row[i + 1];
            row[i + 1] = (prev + usize::from(x != y)).min(row[i] + 1).min(old + 1);
            prev = old;
        }
    }
    row[b.len()]
}
const TOP: &[&str] = &["terminal", "launcher", "layout", "keybinds", "app"];
const LAYOUT: &[&str] = &["columns", "fill", "extra", "empty"];
const APP: &[&str] = &["global-keys", "exclusive-keys"];
const ACTIONS: &[&str] = &[
    "terminal",
    "launcher",
    "focus",
    "move",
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
                let mut d = word.part(p).unknown(
                    "a key name",
                    &names.iter().map(String::as_str).collect::<Vec<_>>(),
                );
                d.expected = "a US key name or code<N> (evdev)".into();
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
                return word.part(p).error(
                    "This modifier appears twice.",
                    "each modifier once, followed by a key",
                );
            }
            if !["mod", "super", "alt", "shift", "ctrl"].contains(&p.to_ascii_lowercase().as_str())
            {
                return word
                    .part(p)
                    .unknown("a modifier", &["Mod", "Super", "Alt", "Shift", "Ctrl"]);
            }
        }
        unreachable!("split always includes a final key")
    })
}
struct Block<'a> {
    kind: &'a str,
    label: Word<'a>,
    fields: BTreeMap<&'a str, Word<'a>>,
    seen_keys: BTreeSet<Combo>,
    entries: usize,
}
fn suffix(i: usize) -> &'static str {
    match (i % 100, i % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    }
}
fn column_index(name: &str, count: usize) -> Option<usize> {
    match (name, count) {
        ("left", 2 | 3) => Some(0),
        ("right", 2 | 3) => Some(count - 1),
        ("middle", 3) => Some(1),
        _ => {
            let end = name
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(name.len());
            let (number, ending) = name.split_at(end);
            let index = number.parse::<usize>().ok()?;
            (index > 0
                && index <= count
                && !number.starts_with('0')
                && (ending.is_empty() || ending == suffix(index)))
            .then(|| index - 1)
        }
    }
}
fn column_names(count: usize) -> Vec<String> {
    let mut names = Vec::new();
    if (2..=3).contains(&count) {
        names.extend(["left".into(), "right".into()]);
    }
    if count == 3 {
        names.push("middle".into())
    }
    for i in 1..=count {
        names.extend([i.to_string(), format!("{i}{}", suffix(i))]);
    }
    names
}
impl Block<'_> {
    fn finish(self, c: &mut Config, errors: &mut Vec<Diagnostic>) {
        if self.kind == "app" && self.entries == 0 {
            errors.push(self.label.error(
                "This app has no shortcuts.",
                "global-keys or exclusive-keys",
            ));
        }
        if self.kind != "layout" {
            return;
        }
        let Some(weights) = self.fields.get("columns") else {
            errors.push(
                self.label
                    .error("This layout needs column widths.", "columns = 50% 50%"),
            );
            return;
        };
        let mut widths = Vec::new();
        for w in weights.text.split_whitespace() {
            match w.strip_suffix('%').unwrap_or(w).parse::<f64>() {
                Ok(n) if n > 0.0 && n.is_finite() => widths.push(n),
                _ => errors.push(weights.part(w).error(
                    format!("'{w}' is not a positive column width."),
                    "a positive number such as 25 or 25%",
                )),
            }
        }
        let count = weights.text.split_whitespace().count();
        let mut column = |w: Word| {
            let found = column_index(w.text, count);
            if found.is_none() {
                let names = column_names(count);
                let mut d = w.unknown(
                    "a column in this layout",
                    &names.iter().map(String::as_str).collect::<Vec<_>>(),
                );
                if w.text == "middle" {
                    d.message = "'middle' needs exactly three columns.".into();
                }
                errors.push(d);
            }
            found
        };
        let order: Vec<_> = match self.fields.get("fill") {
            Some(v) => v
                .text
                .split(',')
                .filter_map(|s| column(v.part(s.trim())))
                .collect(),
            None => (0..count).collect(),
        };
        let extra = self
            .fields
            .get("extra")
            .and_then(|v| column(*v))
            .or(order.last().copied());
        let keep = self.fields.get("empty").is_some_and(|v| match v.text {
            "collapse" => false,
            "keep" => true,
            _ => {
                errors.push(v.unknown("an empty-column setting", &["keep", "collapse"]));
                false
            }
        });
        if let Some(extra) = extra
            && widths.len() == count
            && !order.is_empty()
        {
            c.layouts.push(Layout::new(
                self.label.text.into(),
                widths,
                order,
                extra,
                keep,
            ));
        }
    }
    fn entry(
        &mut self,
        key: Word<'_>,
        value: Word<'_>,
        c: &mut Config,
        modifier: u32,
        errors: &mut Vec<Diagnostic>,
    ) {
        self.entries += 1;
        match self.kind {
            "keybinds" => {
                let k = combo(key, modifier);
                // All actions take at most two words. Retain the third for diagnostics.
                let mut storage = [""; 3];
                let mut len = 0;
                for (i, w) in value.text.split_whitespace().take(3).enumerate() {
                    storage[i] = w;
                    len = i + 1
                }
                let words = &storage[..len];
                let a = if words == ["none"] {
                    Ok(None)
                } else {
                    action(words).map(Some).ok_or_else(|| {
                        let op = words[0];
                        if !ACTIONS.contains(&op) {
                            return value.part(op).unknown("an action", ACTIONS);
                        }
                        let takes_arg =
                            matches!(op, "focus" | "move" | "layout" | "workspace" | "send");
                        let length = 1 + usize::from(takes_arg);
                        if let Some(extra) = words.get(length) {
                            return value.part(extra).error(
                                "Remove the extra words after this action.",
                                words[..length].join(" "),
                            );
                        }
                        let arg = value.part(words.get(1).copied().unwrap_or(op));
                        match op {
                            "focus" | "move" => {
                                arg.unknown("a direction", &["left", "right", "up", "down"])
                            }
                            "layout" => arg.unknown("a layout action", &["next", "prev"]),
                            "workspace" | "send" => arg
                                .error("Choose a workspace from 1 to 10.", "a number from 1 to 10"),
                            _ => arg.error("This action takes no other words.", op),
                        }
                    })
                };
                let k = k.map_err(|d| errors.push(d)).ok();
                if let Some(k) = k
                    && !self.seen_keys.insert(k)
                {
                    errors
                        .push(key.error("This shortcut appears twice.", "one entry per shortcut"));
                }
                match a {
                    Ok(a) => {
                        if let Some(k) = k
                            && super::keymap::lookup(modifier, k.modifiers, k.key) != a
                        {
                            c.keys.overrides.insert(k, a);
                        }
                    }
                    Err(d) => errors.push(d),
                }
            }
            "app" => {
                if !APP.contains(&key.text) {
                    errors.push(key.unknown("a setting here", APP));
                    return;
                }
                for item in value.text.split(',') {
                    match combo(value.part(item.trim()), modifier) {
                        Ok(combo) => c.keys.pass.push(PassRule {
                            combo,
                            exclusive: key.text == "exclusive-keys",
                            literal: self.label.text.trim_matches('*').into(),
                            leading: self.label.text.starts_with('*'),
                            trailing: self.label.text.ends_with('*'),
                        }),
                        Err(d) => errors.push(d),
                    }
                }
            }
            _ => {}
        }
    }
}
pub(super) fn parse(source: &str, modifier: u32) -> Result<Config, Vec<Diagnostic>> {
    let mut c = Config::default();
    let mut errors = Vec::new();
    let mut block: Option<Block> = None;
    let mut seen = BTreeSet::new();
    for (i, source) in source.lines().enumerate() {
        let text = source.split('#').next().unwrap().trim();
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
                b.finish(&mut c, &mut errors)
            } else {
                errors.push(word.error("This '}' has no opening block.", "a setting or block"));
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
            if let Some(b) = block.take() {
                errors.push(b.label.error(
                    "This block is missing its closing '}'.",
                    "'}' before the next block",
                ));
                b.finish(&mut c, &mut errors)
            }
            let parts: Vec<_> = header.split_whitespace().collect();
            let label = word.part(parts.get(1).copied().unwrap_or(first));
            match parts.as_slice() {
                ["keybinds"] | ["layout" | "app", _] => {}
                ["keybinds" | "layout" | "app", ..] => errors.push(word.error(
                    "Check the name before '{'.",
                    "layout <name> {, app <app-id> {, or keybinds {",
                )),
                _ => errors.push(
                    word.part(first)
                        .unknown("a block name", &["layout", "app", "keybinds"]),
                ),
            }
            if !seen.insert((first, label.text)) {
                errors.push(label.error(
                    format!("'{0}' is already defined.", label.text),
                    "a unique block name",
                ));
            }
            if first == "app" && label.text.trim_matches('*').contains('*') {
                errors.push(label.error(
                    "Put wildcards only at the ends of the app id.",
                    "an app id such as *chat or chat*",
                ));
            }
            let b = Block {
                kind: first,
                label,
                fields: Default::default(),
                seen_keys: Default::default(),
                entries: 0,
            };
            if text.ends_with('}') {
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
            errors.push(word.part(first).error(
                "This line needs '=' or an opening '{'.",
                "name = value or a block header ending in '{'",
            ));
            continue;
        };
        let key = word.part(text[..i].trim());
        let value = word.part(text[i + 1..].trim());
        if value.text.is_empty() {
            errors.push(key.error("Type a value after '='.", "a value on the same line"));
            continue;
        }
        if let Some(b) = block.as_mut() {
            if b.kind == "layout" && !LAYOUT.contains(&key.text) {
                errors.push(key.unknown("a setting here", LAYOUT));
                continue;
            }
            if matches!(b.kind, "layout" | "app") && b.fields.insert(key.text, value).is_some() {
                errors.push(key.error("This setting appears twice.", "one entry for each setting"));
            }
            b.entry(key, value, &mut c, modifier, &mut errors);
        } else {
            match key.text {
                "terminal" => c.terminal = Some(value.text.into()),
                "launcher" => c.launcher = Some(value.text.into()),
                _ => errors.push(key.unknown("a setting here", TOP)),
            }
        }
    }
    if let Some(b) = block {
        errors.push(b.label.error(
            "This block is missing its closing '}'.",
            "'}' on its own line",
        ));
        b.finish(&mut c, &mut errors)
    }
    errors.sort_by_key(|d| (d.line, d.column));
    if errors.is_empty() {
        Ok(c)
    } else {
        Err(errors)
    }
}
