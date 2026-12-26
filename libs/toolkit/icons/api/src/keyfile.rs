//! Zero-allocation scanner for `[Group]` / `key=value` files (`.desktop`, `index.theme`,
//! thumbnailer entries).

/// One meaningful line: a `[Name]` header or a trimmed `key=value` pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line<'a> {
    Group(&'a str),
    Entry { key: &'a str, value: &'a str },
}

/// Header name of `line` when it reads `[Name]`; surrounding whitespace is ignored.
pub fn group(line: &str) -> Option<&str> {
    line.trim()
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
}

/// Scans `text`, skipping blank lines, `#` comments and lines that are neither a header
/// nor contain `=`. Keys and values are trimmed; the first `=` splits.
///
/// ```text
/// use stilra_icons_api::keyfile::{Line, lines};
///
/// let found: Vec<_> = lines("# c\n[A]\nk = v\n").collect();
/// assert_eq!(found, [Line::Group("A"), Line::Entry { key: "k", value: "v" }]);
/// ```
pub fn lines(text: &str) -> impl Iterator<Item = Line<'_>> {
    selected(text, |_| true)
}

/// Keep every group heading but trim values only for requested keys.
/// The predicate sees trimmed keys even before the first group.
///
/// ```
/// use stilra_icons_api::keyfile::{Line, selected};
/// let items: Vec<_> = selected("[App]\nName= Café \nName[da]=Kaffe", |key| key == "Name").collect();
/// assert_eq!(items, [Line::Group("App"), Line::Entry { key: "Name", value: "Café" }]);
/// ```
pub fn selected<'a>(text: &'a str, keep: impl Fn(&str) -> bool) -> impl Iterator<Item = Line<'a>> {
    text.lines().map(str::trim_start).filter_map(move |line| {
        if line.is_empty() || line.starts_with('#') {
            return None;
        }

        if line.starts_with('[')
            && let Some(name) = group(line)
        {
            return Some(Line::Group(name));
        }

        let (key, value) = line.split_once('=')?;

        let key = key.trim_end();
        keep(key).then(|| Line::Entry {
            key,
            value: value.trim(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_noise_and_trims() {
        let text = "Orphan=1\r\n[Entry]\r\n[Broken\r\n blank \r\nName = café\r\n#x=1\r\n";
        let found: Vec<_> = lines(text).collect();

        assert_eq!(
            found,
            [
                Line::Entry {
                    key: "Orphan",
                    value: "1"
                },
                Line::Group("Entry"),
                Line::Entry {
                    key: "Name",
                    value: "café"
                },
            ]
        );
    }
}
