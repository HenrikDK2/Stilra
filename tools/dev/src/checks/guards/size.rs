//! Crate size review: 25000 Rust source lines is a review target, not a gate.
//! Named targets in tools/scripts/checks/baselines/crate-size-caps retain architecture context.
//! Large crates and stale targets are reported without failing lint.

use crate::common::{Result, finish, repo};
use std::collections::BTreeMap;
use std::process::ExitCode;

const CEILING: usize = 25_000;
const CAPS: &str = "tools/scripts/checks/baselines/crate-size-caps";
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

/// `crate-sizes`: one `crate<TAB>lines<TAB>target<TAB>source` row per crate, the counts `check-guards` reports.
pub fn table(args: &[String]) -> ExitCode {
    finish(rows(args))
}

fn rows(args: &[String]) -> Result<()> {
    if !args.is_empty() {
        return Err("usage: crate-sizes".to_string());
    }

    let text = std::fs::read_to_string(repo::root().join(CAPS))
        .map_err(|error| format!("{CAPS}: {error}"))?;
    let caps = parse(&text)?;

    for (directory, lines) in sizes()? {
        let (target, source) = match caps.get(&directory) {
            Some(entry) => (entry.cap, "listed"),
            None => (CEILING, "default"),
        };
        println!("{directory}\t{lines}\t{target}\t{source}");
    }

    Ok(())
}

fn round_up(lines: usize) -> usize {
    lines.div_ceil(500) * 500
}

fn advice(directory: &str, lines: usize, cap: Option<&Cap>) -> Option<String> {
    match cap {
        None if lines > CEILING => Some(format!(
            "{directory}: {lines} lines (target {CEILING}); review crate boundaries"
        )),
        Some(entry) if lines > entry.cap => Some(format!(
            "{directory}: {lines} lines exceed target {} in {CAPS}; review growth",
            entry.cap
        )),
        Some(entry) if entry.cap <= CEILING => Some(format!(
            "{directory}: target {} is within default; consider removal from {CAPS}",
            entry.cap
        )),
        Some(entry) if entry.cap - lines > entry.slack => Some(format!(
            "{directory}: {lines} lines, target {} is over {} above; consider {} in {CAPS}",
            entry.cap,
            entry.slack,
            round_up(lines)
        )),
        _ => None,
    }
}

pub fn report() -> Result<()> {
    let text = std::fs::read_to_string(repo::root().join(CAPS))
        .map_err(|error| format!("{CAPS}: {error}"))?;
    let caps = parse(&text)?;
    let sizes = sizes()?;
    let mut notes: Vec<String> = sizes
        .iter()
        .filter_map(|(directory, lines)| advice(directory, *lines, caps.get(directory)))
        .collect();

    for directory in caps.keys().filter(|dir| !sizes.contains_key(*dir)) {
        notes.push(format!("{directory}: listed in {CAPS} but has no sources"));
    }

    if let (true, Some((directory, lines))) = (
        notes.is_empty(),
        sizes.iter().max_by_key(|(_, lines)| **lines),
    ) {
        println!(
            "crate size ({} crates, largest {directory} {lines}; {} targets)",
            sizes.len(),
            caps.len()
        );
    }

    for note in notes {
        println!("crate size advice: {note}");
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Cap, advice};

    #[test]
    fn crate_size_advice_marks_growth_and_stale_targets() {
        let cap = Cap {
            cap: 30_000,
            slack: 1_000,
        };

        assert!(advice("a", 25_001, None).is_some());
        assert!(advice("a", 24_999, None).is_none());
        assert!(advice("a", 30_001, Some(&cap)).is_some());
        assert!(advice("a", 28_000, Some(&cap)).unwrap().contains("28000"));
        assert!(advice("a", 29_500, Some(&cap)).is_none());
    }
}
