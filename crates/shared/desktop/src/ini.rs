//! Key-file parsing shared by `index.theme` and `.desktop` files.

use super::Locale;

/// One `[Name]` group with its `key=value` lines in file order.
///
/// ```
/// use shared_desktop::ini;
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

    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            sections.push(Section {
                name: name.to_owned(),
                entries: Vec::new(),
            });
        } else if let (Some(section), Some((key, value))) =
            (sections.last_mut(), line.split_once('='))
        {
            section
                .entries
                .push((key.trim().to_owned(), value.trim().to_owned()));
        }
    }

    sections
}

pub fn section<'a>(sections: &'a [Section], name: &str) -> Option<&'a Section> {
    sections.iter().find(|section| section.name == name)
}

/// Splits a comma-separated list value (`index.theme` style).
pub fn list(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
}

/// Splits a semicolon-separated list value (`.desktop` style); `\;` is a literal semicolon.
///
/// ```
/// use shared_desktop::ini;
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
/// ```
/// use shared_desktop::ini;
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
