//! Crate size ceiling: 25000 lines of Rust under `src/` per crate.
//!
//! A crate above the ceiling needs a line in scripts/checks/crate-size-caps:
//! `<crate dir> <cap> <slack> <reason>`. The check fails when the crate exceeds its cap, and
//! when it is more than `slack` lines under it: lower the cap then (ratchet).

use crate::common::{Result, repo};
use std::collections::BTreeMap;

const CEILING: usize = 25_000;
const CAPS: &str = "scripts/checks/crate-size-caps";
const ROOTS: &[&str] = &["packages", "libs", "tools"];

struct Cap {
    cap: usize,
    slack: usize,
}

fn number(text: &str) -> Result<usize> {
    text.parse()
        .map_err(|_| format!("{CAPS}: bad number {text}"))
}

fn parse(text: &str) -> Result<BTreeMap<String, Cap>> {
    let mut caps = BTreeMap::new();

    for line in text
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
    {
        let fields: Vec<&str> = line.splitn(4, char::is_whitespace).collect();
        let [directory, cap, slack, reason] = fields[..] else {
            return Err(format!(
                "{CAPS}: want '<dir> <cap> <slack> <reason>': {line}"
            ));
        };

        if reason.trim().is_empty() {
            return Err(format!("{CAPS}: {directory} needs a reason"));
        }

        let entry = Cap {
            cap: number(cap)?,
            slack: number(slack)?,
        };

        caps.insert(directory.to_string(), entry);
    }

    Ok(caps)
}

/// Lines of Rust under `src/` per crate directory.
fn sizes() -> Result<BTreeMap<String, usize>> {
    let mut sizes = BTreeMap::new();

    for (name, text) in super::rust_sources(ROOTS)? {
        if let Some((directory, _)) = name.split_once("/src/") {
            *sizes.entry(directory.to_string()).or_insert(0) += text.lines().count();
        }
    }

    Ok(sizes)
}

fn round_up(lines: usize) -> usize {
    lines.div_ceil(500) * 500
}

fn problem(directory: &str, lines: usize, cap: Option<&Cap>) -> Option<String> {
    match cap {
        None if lines > CEILING => Some(format!(
            "{directory}: {lines} lines of Rust (ceiling {CEILING}); split the crate"
        )),
        Some(entry) if lines > entry.cap => Some(format!(
            "{directory}: {lines} lines exceed its cap {} in {CAPS}; split, never raise",
            entry.cap
        )),
        Some(entry) if entry.cap <= CEILING => Some(format!(
            "{directory}: cap {} is within the ceiling; remove it from {CAPS}",
            entry.cap
        )),
        Some(entry) if entry.cap - lines > entry.slack => Some(format!(
            "{directory}: {lines} lines, cap {} is over {} above; lower it to {} in {CAPS}",
            entry.cap,
            entry.slack,
            round_up(lines)
        )),
        _ => None,
    }
}

pub fn check() -> Result<Vec<String>> {
    let text = std::fs::read_to_string(repo::root().join(CAPS))
        .map_err(|error| format!("{CAPS}: {error}"))?;
    let caps = parse(&text)?;
    let sizes = sizes()?;
    let mut problems: Vec<String> = sizes
        .iter()
        .filter_map(|(directory, lines)| problem(directory, *lines, caps.get(directory)))
        .collect();

    for directory in caps.keys().filter(|dir| !sizes.contains_key(*dir)) {
        problems.push(format!("{directory}: listed in {CAPS} but has no sources"));
    }

    if let (true, Some((directory, lines))) = (
        problems.is_empty(),
        sizes.iter().max_by_key(|(_, lines)| **lines),
    ) {
        println!(
            "crate size ok ({} crates, largest {directory} {lines}; {} capped)",
            sizes.len(),
            caps.len()
        );
    }

    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::{Cap, problem};

    #[test]
    fn crate_over_ceiling_needs_a_cap_that_ratchets_down() {
        let cap = Cap {
            cap: 30_000,
            slack: 1_000,
        };

        assert!(problem("a", 25_001, None).is_some());
        assert!(problem("a", 24_999, None).is_none());
        assert!(problem("a", 30_001, Some(&cap)).is_some());
        assert!(problem("a", 28_000, Some(&cap)).unwrap().contains("28000"));
        assert!(problem("a", 29_500, Some(&cap)).is_none());
    }
}
