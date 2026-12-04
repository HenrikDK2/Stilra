//! Column names in layout settings: `left`, `middle`, `right`, and 1-based numbers.

/// English ordinal suffix for a 1-based column number, such as `st` in `1st`.
fn suffix(index: usize) -> &'static str {
    match (index % 100, index % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    }
}

/// Converts a column name to its 0-based index in a layout with `count` columns.
/// `left` and `right` need two or three columns and `middle` exactly three; numbers
/// such as `2` or `2nd` must lie in `1..=count` and have no leading zero.
pub(super) fn column_index(name: &str, count: usize) -> Option<usize> {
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

/// Lists every name `column_index` accepts for `count` columns, for suggestions.
pub(super) fn column_names(count: usize) -> Vec<String> {
    let mut names = Vec::new();

    if (2..=3).contains(&count) {
        names.extend(["left".into(), "right".into()]);
    }

    if count == 3 {
        names.push("middle".into())
    }

    for index in 1..=count {
        names.extend([index.to_string(), format!("{index}{}", suffix(index))]);
    }

    names
}
