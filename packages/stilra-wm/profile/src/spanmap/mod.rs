//! wm span names to kind, stage and source entry points, and the
//! wm main-loop token map.

mod data;

use std::sync::LazyLock;

pub use data::{FAMILIES, OPTIONAL, SPANS, TOKENS};

/// Source root the entry paths are shortened against.
pub const WM: &str = "packages/stilra-wm/main/src/";

/// `SPANS` positions ordered by name; equal names keep table order.
static BY_NAME: LazyLock<Box<[u16]>> = LazyLock::new(|| {
    let mut order: Box<[u16]> = (0..SPANS.len() as u16).collect();
    order.sort_by_key(|position| SPANS[usize::from(*position)].0);

    order
});

/// The first row called `name`: every trace event asks, so no table scan.
fn row(name: &str) -> Option<&'static data::Span> {
    let start = BY_NAME.partition_point(|position| SPANS[usize::from(*position)].0 < name);

    BY_NAME
        .get(start)
        .map(|position| &SPANS[usize::from(*position)])
        .filter(|row| row.0 == name)
}

/// Kind (`cpu`, `gpu`, ...) of a span name.
pub fn kind(name: &str) -> Option<&'static str> {
    row(name).map(|row| row.1)
}

/// Pipeline stage of a span name.
pub fn stage(name: &str) -> Option<&'static str> {
    row(name).map(|row| row.2)
}

/// True when `name` is a mapped span.
pub fn known(name: &str) -> bool {
    row(name).is_some()
}

/// `file::function` strings (short path under the wm source root, or `crate/src/...` for other
/// wm crates), deduplicated in order. Panics on an unknown name.
pub fn entries(names: &[&str]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();

    for name in names {
        let row = row(name).unwrap_or_else(|| panic!("unknown span {name}"));

        for (path, function) in row.3 {
            let short = path
                .strip_prefix(WM)
                .or_else(|| path.strip_prefix("packages/stilra-wm/"));
            let text = format!("{}::{function}", short.unwrap_or(path));

            // perf-ok: small fixed list
            if !found.contains(&text) {
                found.push(text);
            }
        }
    }

    found
}

/// Name of a wm main-loop token; unknown tokens say so with their value.
pub fn token_name(token: i128) -> String {
    if let Some(row) = TOKENS.iter().find(|row| i128::from(row.0) == token) {
        return row.1.to_string();
    }

    for (first, end, name, _) in FAMILIES {
        if i128::from(*first) <= token && token < i128::from(*end) {
            return format!("{name} {}", token - i128::from(*first));
        }
    }

    format!("unmapped wm token {token}")
}

/// Label of a `*.wakeups.json` source: its registered name, or the wm token map.
pub fn source_label(component: &str, name: &str, token: Option<i128>) -> String {
    if !name.is_empty() {
        return name.to_string();
    }

    let Some(token) = token else {
        return "unidentified wake source".into();
    };

    if component == "wm" {
        token_name(token)
    } else {
        format!("token {token}")
    }
}

#[cfg(test)]
mod tests {
    use super::{SPANS, row};

    #[test]
    fn indexed_lookup_finds_the_first_table_row_of_every_name() {
        for span in SPANS {
            let first = SPANS.iter().find(|other| other.0 == span.0);
            assert_eq!(row(span.0), first, "{}", span.0);
        }

        assert!(row("").is_none());
        assert!(row("unmapped-span").is_none());
        assert!(row("~").is_none());
    }
}
