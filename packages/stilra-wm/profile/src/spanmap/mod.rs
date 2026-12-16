//! wm span names to kind, stage and source entry points, and the
//! wm main-loop token map.

mod data;

pub use data::{FAMILIES, OPTIONAL, SPANS, TOKENS};

/// Source root the entry paths are shortened against.
pub const WM: &str = "packages/stilra-wm/main/src/";

fn row(name: &str) -> Option<&'static data::Span> {
    // perf-ok: small fixed list
    SPANS.iter().find(|row| row.0 == name)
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
/// wm crates), deduplicated in order. Panics on an unknown name, like the Python `KeyError`.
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
