//! `journey-boot gate [--full] [NAME...]`: the tier-2 cases the merge gate runs, one fresh
//! sandbox each. Without names: every per-merge case (`--full` adds the full-suite-only ones).
//! A failure prints `journey-boot: NAME FAILED: <first line>`.

use crate::host::Host;
use crate::proflogs::{CASES, FULL_SUITE_ONLY};
use crate::{appsmisc, greeter_login, lock_idle, proflogs};
use std::io;
use std::time::{Duration, Instant};

/// Cases that have their own runner beside `proflogs::CASES`.
const OTHERS: &[&str] = &["lock-idle", "greeter-login", "terminal"];

/// Every tier-2 case name, per-merge ones first.
pub fn names(full: bool) -> Vec<&'static str> {
    let mut all: Vec<&'static str> = CASES.iter().map(|case| case.name).collect();
    all.extend(OTHERS);
    all.sort_by_key(|name| FULL_SUITE_ONLY.contains(name));

    if !full {
        all.retain(|name| !FULL_SUITE_ONLY.contains(name));
    }

    all
}

fn run_one(host: &Host, name: &str) -> io::Result<Duration> {
    match name {
        "lock-idle" => lock_idle::run(host, 0).map(|run| run.total),
        "greeter-login" => greeter_login::run(host, 0).map(|run| run.total),
        "terminal" => appsmisc::run(host, name, 0),
        _ => proflogs::run(host, name, 0),
    }
}

/// Run `requested` (or the default set); true when every case passed.
pub fn run(requested: &[String], full: bool) -> io::Result<bool> {
    let mut host = Host::from_env(&std::env::current_dir()?)?;
    let _snapshot = host.snapshot_binaries()?;
    let known = names(true);

    let list: Vec<String> = if requested.is_empty() {
        names(full).into_iter().map(str::to_owned).collect()
    } else {
        requested.to_vec()
    };
    let mut failed = 0;

    for name in &list {
        if !known.contains(&name.as_str()) {
            return Err(io::Error::other(format!("no tier-2 case {name}")));
        }

        let started = Instant::now();

        match run_one(&host, name) {
            Ok(_) => println!(
                "journey-boot: {name} ok {} ms",
                started.elapsed().as_millis()
            ),
            Err(error) => {
                failed += 1;
                let first = error.to_string();
                println!(
                    "journey-boot: {name} FAILED: {}",
                    first.lines().next().unwrap_or("")
                );
                eprintln!("{error}");
            }
        }
    }

    println!(
        "journey-boot: {}/{} passed",
        list.len() - failed,
        list.len()
    );

    Ok(failed == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchors(text: &str) -> Vec<String> {
        text.lines()
            .filter(|line| line.starts_with('#'))
            .map(|line| {
                line.trim_start_matches('#')
                    .trim()
                    .to_lowercase()
                    .chars()
                    .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-')
                    .map(|c| if c == ' ' { '-' } else { c })
                    .collect()
            })
            .collect()
    }

    // Risk: a renamed behaviour-doc heading leaves a tier-2 case pointing at nothing, so the
    // case no longer says which documented behaviour it guards.
    #[test]
    fn every_case_names_an_existing_behavior_section() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");

        for case in CASES {
            let (file, heading) = case.doc.split_once('#').expect("doc is file#heading");
            let text = std::fs::read_to_string(root.join(file))
                .unwrap_or_else(|error| panic!("{}: {file}: {error}", case.name));

            assert!(
                anchors(&text).iter().any(|anchor| anchor == heading),
                "{}: no heading #{heading} in {file}",
                case.name
            );
        }
    }
}
