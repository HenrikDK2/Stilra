//! Crate size guard: runtime crates must stay <= 5,000 Rust src/ lines (or within a
//! shrink-only transition cap in tools/scripts/checks/baselines/crate-size-caps).
//! Tools and test harnesses remain advisory at 25,000 lines.

use crate::common::{Result, finish, repo};
use std::collections::BTreeMap;
use std::process::ExitCode;

const RUNTIME_CEILING: usize = 5_000;
const ADVISORY_CEILING: usize = 25_000;
const CAPS: &str = "tools/scripts/checks/baselines/crate-size-caps";
const ROOTS: &[&str] = &["packages", "libs", "tools"];
const NON_RUNTIME_CRATES: &[&str] = &[
    "libs/support/journey",
    "libs/support/journey-boot",
    "libs/support/fakes",
    "libs/support/test",
    "libs/support/unit",
    "libs/support/unit-macros",
    "libs/support/wm-control",
    "libs/support/fixtures",
    "packages/stilra-wm/journey",
    "packages/stilra-wm/flow-client",
    "packages/stilra-wm/bench",
];

struct Cap {
    cap: usize,
    slack: usize,
}

fn is_runtime_crate(directory: &str) -> bool {
    (directory.starts_with("packages/") || directory.starts_with("libs/"))
        && !NON_RUNTIME_CRATES.contains(&directory)
}

fn default_ceiling(directory: &str) -> usize {
    if is_runtime_crate(directory) {
        RUNTIME_CEILING
    } else {
        ADVISORY_CEILING
    }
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
            None => (default_ceiling(&directory), "default"),
        };
        println!("{directory}\t{lines}\t{target}\t{source}");
    }

    Ok(())
}

fn round_up(lines: usize, step: usize) -> usize {
    lines.div_ceil(step) * step
}

fn runtime_problem(directory: &str, lines: usize, cap: Option<&Cap>) -> Option<String> {
    match cap {
        None if lines > RUNTIME_CEILING => Some(format!(
            "{directory}: {lines} lines exceed runtime crate ceiling {RUNTIME_CEILING}; \
             split by ownership"
        )),
        Some(entry) if lines > entry.cap => Some(format!(
            "{directory}: {lines} lines exceed transition cap {} in {CAPS}; \
             shrink toward {RUNTIME_CEILING}",
            entry.cap
        )),
        Some(entry) if entry.cap <= RUNTIME_CEILING => Some(format!(
            "{directory}: transition cap {} is at or below {RUNTIME_CEILING}; remove from {CAPS}",
            entry.cap
        )),
        Some(entry) if lines <= RUNTIME_CEILING => Some(format!(
            "{directory}: {lines} lines now within {RUNTIME_CEILING}; \
             remove stale cap {} from {CAPS}",
            entry.cap
        )),
        Some(entry) if entry.cap - lines > entry.slack => Some(format!(
            "{directory}: {lines} lines, cap {} is over {} above; lower to {} in {CAPS}",
            entry.cap,
            entry.slack,
            round_up(lines, 100)
        )),
        _ => None,
    }
}

fn advisory_note(directory: &str, lines: usize, cap: Option<&Cap>) -> Option<String> {
    match cap {
        None if lines > ADVISORY_CEILING => Some(format!(
            "{directory}: {lines} lines (target {ADVISORY_CEILING}); review crate boundaries"
        )),
        Some(entry) if lines > entry.cap => Some(format!(
            "{directory}: {lines} lines exceed target {} in {CAPS}; review growth",
            entry.cap
        )),
        Some(entry) if entry.cap <= ADVISORY_CEILING => Some(format!(
            "{directory}: target {} is within default; consider removal from {CAPS}",
            entry.cap
        )),
        Some(entry) if entry.cap - lines > entry.slack => Some(format!(
            "{directory}: {lines} lines, target {} is over {} above; consider {} in {CAPS}",
            entry.cap,
            entry.slack,
            round_up(lines, 500)
        )),
        _ => None,
    }
}

fn evaluate(
    sizes: &BTreeMap<String, usize>,
    caps: &BTreeMap<String, Cap>,
) -> (Vec<String>, Vec<String>) {
    let mut problems = Vec::new();
    let mut notes = Vec::new();

    for (directory, &lines) in sizes {
        let cap = caps.get(directory);
        if is_runtime_crate(directory) {
            if let Some(problem) = runtime_problem(directory, lines, cap) {
                problems.push(problem);
            }
        } else if let Some(note) = advisory_note(directory, lines, cap) {
            notes.push(note);
        }
    }

    for directory in caps.keys().filter(|dir| !sizes.contains_key(*dir)) {
        let message = format!("{directory}: listed in {CAPS} but has no sources");
        if is_runtime_crate(directory) {
            problems.push(message);
        } else {
            notes.push(message);
        }
    }

    (problems, notes)
}

pub fn check() -> Result<Vec<String>> {
    let text = std::fs::read_to_string(repo::root().join(CAPS))
        .map_err(|error| format!("{CAPS}: {error}"))?;
    let caps = parse(&text)?;
    let sizes = sizes()?;
    let (problems, notes) = evaluate(&sizes, &caps);

    if let (true, true, Some((directory, lines))) = (
        problems.is_empty(),
        notes.is_empty(),
        sizes.iter().max_by_key(|(_, lines)| **lines),
    ) {
        println!(
            "crate size ({} crates, largest {directory} {lines}; {} caps)",
            sizes.len(),
            caps.len()
        );
    }

    for note in notes {
        println!("crate size advice: {note}");
    }

    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::{Cap, evaluate};
    use std::collections::BTreeMap;

    #[test]
    fn unlisted_runtime_crate_over_5000_fails() {
        let sizes = BTreeMap::from([
            ("packages/stilra-demo/main".into(), 5_001),
            ("libs/platform/ok".into(), 5_000),
        ]);
        let (problems, notes) = evaluate(&sizes, &BTreeMap::new());

        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("packages/stilra-demo/main"));
        assert!(problems[0].contains("5000"));
        assert!(notes.is_empty());
    }

    #[test]
    fn listed_runtime_crate_enforces_shrink_only_cap() {
        let caps = BTreeMap::from([
            (
                "packages/stilra-demo/over".into(),
                Cap {
                    cap: 8_000,
                    slack: 300,
                },
            ),
            (
                "packages/stilra-demo/stale".into(),
                Cap {
                    cap: 8_000,
                    slack: 300,
                },
            ),
            (
                "packages/stilra-demo/ok".into(),
                Cap {
                    cap: 8_000,
                    slack: 300,
                },
            ),
        ]);
        let sizes = BTreeMap::from([
            ("packages/stilra-demo/over".into(), 8_001),
            ("packages/stilra-demo/stale".into(), 7_500),
            ("packages/stilra-demo/ok".into(), 7_850),
        ]);
        let (problems, notes) = evaluate(&sizes, &caps);

        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].contains("packages/stilra-demo/over"));
        assert!(problems[1].contains("packages/stilra-demo/stale"));
        assert!(problems[1].contains("7500"));
        assert!(notes.is_empty());
    }

    #[test]
    fn tools_and_test_harnesses_over_5000_do_not_fail() {
        let sizes = BTreeMap::from([
            ("tools/dev".into(), 34_856),
            ("libs/support/journey".into(), 7_010),
            ("libs/support/journey-boot".into(), 6_267),
            ("packages/stilra-wm/bench".into(), 9_000),
            ("packages/stilra-wm/journey".into(), 6_000),
            ("packages/stilra-wm/flow-client".into(), 6_000),
        ]);
        let (problems, notes) = evaluate(&sizes, &BTreeMap::new());

        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("tools/dev"));
    }

    #[test]
    fn listed_runtime_crate_at_or_below_ceiling_requires_removal_even_within_slack() {
        let caps = BTreeMap::from([
            (
                "packages/stilra-wm/session".into(),
                Cap {
                    cap: 5_100,
                    slack: 200,
                },
            ),
            (
                "packages/stilra-demo/exact".into(),
                Cap {
                    cap: 5_100,
                    slack: 200,
                },
            ),
        ]);
        let sizes = BTreeMap::from([
            ("packages/stilra-wm/session".into(), 4_994),
            ("packages/stilra-demo/exact".into(), 5_000),
        ]);
        let (problems, notes) = evaluate(&sizes, &caps);

        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].contains("packages/stilra-demo/exact"));
        assert!(problems[0].contains("remove stale cap"));
        assert!(problems[1].contains("packages/stilra-wm/session"));
        assert!(problems[1].contains("remove stale cap"));
        assert!(notes.is_empty());
    }
}
