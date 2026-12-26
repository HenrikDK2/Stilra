//! Sections of `.desktop`-style key files over the shared keyfile scanner.

use super::Locale;
use crate::keyfile::{self, Line};

/// One `[Name]` group with its `key=value` lines in file order.
///
/// ```text
/// use stilra_desktop_api::ini;
///
/// let sections = ini::parse("[Group]\nKey=value\nKey[de]=Wert\n");
/// let group = ini::section(&sections, "Group").unwrap();
///
/// assert_eq!(group.get("Key"), Some("value"));
/// ```
pub struct Section {
    pub name: String,
    entries: Vec<(String, String)>,
}

impl Section {
    /// Value of the unlocalized `key`; `Name[de]`-style keys never match.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    /// Value of `key` in the best matching language of `locale`, else the unlocalized one.
    pub fn get_localized(&self, key: &str, locale: &Locale) -> Option<&str> {
        let localized = locale
            .candidates()
            .into_iter()
            .find_map(|tag| self.get(&format!("{key}[{tag}]")));

        localized.or_else(|| self.get(key))
    }
}

pub fn parse(text: &str) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();

    for line in keyfile::lines(text) {
        match line {
            Line::Group(name) => sections.push(Section {
                name: name.to_owned(),
                entries: Vec::new(),
            }),
            Line::Entry { key, value } => {
                if let Some(section) = sections.last_mut() {
                    section.entries.push((key.to_owned(), value.to_owned()));
                }
            }
        }
    }

    sections
}

/// Parses only `group`, keeping the keys `keep` accepts; everything else is
/// skipped without allocating. Stops at the first group after `group`.
pub fn parse_group(text: &str, group: &str, keep: impl Fn(&str) -> bool) -> Option<Section> {
    let mut found: Option<Section> = None;

    for line in keyfile::selected(text, keep) {
        match line {
            Line::Group(name) => {
                if found.is_some() {
                    break;
                }

                if name == group {
                    found = Some(Section {
                        name: name.to_owned(),
                        entries: Vec::new(),
                    });
                }
            }
            Line::Entry { key, value } => {
                if let Some(section) = found.as_mut() {
                    section.entries.push((key.to_owned(), value.to_owned()));
                }
            }
        }
    }

    found
}

pub fn section<'a>(sections: &'a [Section], name: &str) -> Option<&'a Section> {
    sections.iter().find(|section| section.name == name)
}

/// Splits a semicolon-separated list value (`.desktop` style); `\;` is a literal semicolon.
///
/// ```text
/// use stilra_desktop_api::ini;
///
/// assert_eq!(ini::semicolon_list("a;b\\;c;"), ["a", "b;c"]);
/// ```
pub fn semicolon_list(value: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut current = String::new();
    let mut chars = value.chars();

    while let Some(character) = chars.next() {
        match character {
            '\\' => match chars.next() {
                Some(';') => current.push(';'),
                Some(other) => {
                    current.push('\\');
                    current.push(other);
                }
                None => current.push('\\'),
            },
            ';' => items.push(std::mem::take(&mut current)),
            other => current.push(other),
        }
    }

    items.push(current);
    items.retain(|item| !item.is_empty());

    items
}

/// Resolves the string escapes `\s \n \t \r \\`; unknown escapes stay as written.
///
/// ```text
/// use stilra_desktop_api::ini;
///
/// assert_eq!(ini::unescape("a\\sb\\\\c"), "a b\\c");
/// ```
pub fn unescape(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    let mut chars = value.chars();

    while let Some(character) = chars.next() {
        if character != '\\' {
            text.push(character);

            continue;
        }

        match chars.next() {
            Some('s') => text.push(' '),
            Some('n') => text.push('\n'),
            Some('t') => text.push('\t'),
            Some('r') => text.push('\r'),
            Some('\\') => text.push('\\'),
            Some(other) => {
                text.push('\\');
                text.push(other);
            }
            None => text.push('\\'),
        }
    }

    text
}

#[test]
fn selective_reader_keeps_localized_values_from_the_requested_group_only() {
    let source = "[First]\nName=early\n[Entry]\nName=base\nName[de]=Wert\nOther=skip\n[Last]\nName[de_DE]=late\n";
    let entry = parse_group(source, "Entry", |key| key.starts_with("Name")).unwrap();
    assert_eq!(entry.get("Other"), None);
    assert_eq!(entry.get("Name"), Some("base"));
    let locale = Locale::parse("de_DE.UTF-8");
    assert_eq!(entry.get_localized("Name", &locale), Some("Wert"));
}
