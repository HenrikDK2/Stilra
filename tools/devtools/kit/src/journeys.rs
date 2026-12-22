//! Recorded times of the journeys, which `slowest` compares instead of its fixed limit: a journey
//! boots a compositor and real apps, so many take longer than any limit fit for a unit test.
//!
//! The times in `journeys.times` are seconds of the slower of two runs at once. A run is first
//! corrected by the median ratio of all its journeys to their recorded times, which is how much
//! slower this machine or its load is. That ratio is printed when it is high, since a change that
//! slows every journey alike shows only there.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::changed;

pub const FILE: &str = "tools/devtools/kit/journeys.times";
/// The packages that boot a case: only a test target that depends on one can hold journeys.
const HARNESS: [&str; 2] = ["stilra-journey", "wm-journey"];
/// The most a journey may take, as a multiple of its recorded time at the run's pace, plus a
/// margin in seconds for the short ones.
const RATIO: f64 = 1.3;
const MARGIN: f64 = 0.1;
/// The pace from which the report warns. Runs on one machine stayed between 0.97 and 1.13.
const SLOW_PACE: f64 = 1.2;
/// Journeys a run needs before their median says something about the machine.
const ENOUGH: usize = 10;

/// Integration test targets that run journeys, as nextest names them (`package::target`):
/// `tests/journeys.rs`, `tests/journeys_*.rs` or `tests/journey_*.rs` of a package that depends
/// on the harness. The name of a test never matters.
pub fn targets(root: &Path) -> Result<BTreeSet<String>, String> {
    let mut found = BTreeSet::new();
    for manifest in changed::manifests(root)? {
        let text = std::fs::read_to_string(root.join(&manifest))
            .map_err(|e| format!("{manifest}: {e}"))?;
        let Some(package) = changed::package_name(&text).filter(|_| depends(&text)) else {
            continue;
        };
        let tests = root.join(&manifest).with_file_name("tests");
        let Ok(entries) = std::fs::read_dir(tests) else {
            continue;
        };
        for entry in entries {
            let path = entry.map_err(|e| e.to_string())?.path();
            let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let target =
                path.extension().is_some_and(|e| e == "rs") || path.join("main.rs").is_file();
            if target && is_name(name) {
                found.insert(format!("{package}::{name}"));
            }
        }
    }
    Ok(found)
}

fn is_name(target: &str) -> bool {
    target == "journeys" || target.starts_with("journeys_") || target.starts_with("journey_")
}

fn depends(manifest: &str) -> bool {
    manifest.lines().any(|line| {
        let key = line.split(['=', '.', ' ']).next().unwrap_or("");
        HARNESS.contains(&key)
    })
}

/// nextest filters for the tests of `targets` alone and for all others; none without targets.
pub fn filters(targets: &BTreeSet<String>) -> (Option<String>, Option<String>) {
    if targets.is_empty() {
        return (None, None);
    }
    let ids: Vec<String> = targets.iter().map(|t| format!("binary_id(={t})")).collect();
    let only = ids.join(" | ");
    let rest = format!("not ({only})");
    (Some(only), Some(rest))
}

/// `  1.234 package::target module::test` per line; `#` starts a comment.
pub fn parse(text: &str) -> Result<BTreeMap<String, f64>, String> {
    let mut times = BTreeMap::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let entry = line.split_once(' ').and_then(|(seconds, name)| {
            let seconds = seconds.parse::<f64>().ok().filter(|s| *s > 0.0)?;
            Some((name.trim().to_string(), seconds))
        });
        let (name, seconds) = entry.ok_or_else(|| format!("{FILE}: bad line `{line}`"))?;
        if times.insert(name, seconds).is_some() {
            return Err(format!("{FILE}: recorded twice: `{line}`"));
        }
    }
    Ok(times)
}

pub fn format(times: &BTreeMap<String, f64>) -> String {
    let mut text = String::from(
        "# Seconds of each journey, the slower of two runs at once (bin/slowest).\n\
         # Written by `bin/slowest --record NAME|all`; a rise needs a reason in the commit.\n",
    );
    for (name, seconds) in times {
        crate::sayln!(text, "{seconds:6.3} {name}");
    }
    text
}

pub fn read(root: &Path) -> Result<BTreeMap<String, f64>, String> {
    let path = root.join(FILE);
    parse(&std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?)
}

pub fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    let upper = *values.get(middle)?;
    Some(if values.len().is_multiple_of(2) {
        f64::midpoint(values[middle - 1], upper)
    } else {
        upper
    })
}

/// How a run's journeys compare to their recorded times.
#[derive(Debug, Default, PartialEq)]
pub struct Verdict {
    /// The run's median ratio; 1 when too few journeys ran to tell.
    pub pace: f64,
    /// Name, seconds, and the most it may take at this pace.
    pub slower: Vec<(String, f64, f64)>,
    pub unrecorded: Vec<String>,
}

/// Compares `ran` to `recorded`. `RATIO` and `MARGIN` come from measured spread.
pub fn compare(ran: &BTreeMap<String, f64>, recorded: &BTreeMap<String, f64>) -> Verdict {
    let ratios: Vec<f64> = ran
        .iter()
        .filter_map(|(name, seconds)| Some(seconds / recorded.get(name)?))
        .collect();
    let pace = if ratios.len() < ENOUGH {
        1.0
    } else {
        median(ratios).unwrap_or(1.0)
    };
    let mut verdict = Verdict {
        pace,
        ..Verdict::default()
    };
    for (name, seconds) in ran {
        match recorded.get(name) {
            None => verdict.unrecorded.push(name.clone()),
            Some(before) => {
                let most = before * pace * RATIO + MARGIN;
                if *seconds > most {
                    verdict.slower.push((name.clone(), *seconds, most));
                }
            }
        }
    }
    verdict
}

impl Verdict {
    pub fn passed(&self) -> bool {
        self.slower.is_empty() && self.unrecorded.is_empty()
    }
}

pub fn show(verdict: &Verdict, count: usize) -> String {
    let mut out = String::new();
    crate::sayln!(
        out,
        "slowest: {count} journeys at {:.2}x their recorded times; {} clearly slower, {} without a time",
        verdict.pace,
        verdict.slower.len(),
        verdict.unrecorded.len()
    );
    if verdict.pace >= SLOW_PACE {
        crate::sayln!(
            out,
            "slowest: WARNING: the journeys as a whole take {:.2}x their recorded times: a slower \
             machine, other work beside this run, or a change that slows every journey. Compare \
             with a run of the base on this machine.",
            verdict.pace
        );
    }
    for (name, seconds, most) in &verdict.slower {
        crate::sayln!(out, "  {seconds:6.3} s  {name} (at most {most:.3} s)");
    }
    for name in &verdict.unrecorded {
        crate::sayln!(out, "  no recorded time: {name}");
    }
    if let Some(first) = verdict.unrecorded.first() {
        let test = first.rsplit(' ').next().unwrap_or(first);
        crate::sayln!(
            out,
            "  record it with `bin/slowest --record {test}` and commit {FILE}"
        );
    }
    out
}

/// The recorded times after a recording run: those whose name contains `which` change, or every
/// one for `all`, which also drops journeys that no longer exist. A single one is corrected by
/// the pace of the rest, so a slow machine does not raise it.
pub fn update(
    before: &BTreeMap<String, f64>,
    ran: &BTreeMap<String, f64>,
    which: &str,
) -> Result<BTreeMap<String, f64>, String> {
    if which == "all" {
        return Ok(ran.clone());
    }
    let mut after = before.clone();
    let chosen: Vec<_> = ran
        .iter()
        .filter(|(name, _)| name.contains(which))
        .collect();
    if chosen.is_empty() {
        return Err(format!("no journey's name contains `{which}`"));
    }
    let rest: BTreeMap<String, f64> = ran
        .iter()
        .filter(|(name, _)| !name.contains(which))
        .map(|(name, seconds)| (name.clone(), *seconds))
        .collect();
    let pace = compare(&rest, before).pace;
    for (name, seconds) in chosen {
        after.insert(name.clone(), seconds / pace);
    }
    Ok(after)
}

/// `  0.500 -> 0.700 s (+40%)  name` per changed time, the largest rise first.
pub fn changes(before: &BTreeMap<String, f64>, after: &BTreeMap<String, f64>) -> String {
    let mut out = String::new();
    let mut moved = Vec::new();
    for (name, now) in after {
        match before.get(name) {
            Some(was) if format!("{was:.3}") == format!("{now:.3}") => {}
            Some(was) => moved.push((now / was, was, now, name)),
            None => crate::sayln!(out, "  new -> {now:.3} s  {name}"),
        }
    }
    moved.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (ratio, was, now, name) in &moved {
        let percent = (ratio - 1.0) * 100.0;
        crate::sayln!(out, "  {was:.3} -> {now:.3} s ({percent:+.0}%)  {name}");
    }
    for name in before.keys().filter(|name| !after.contains_key(*name)) {
        crate::sayln!(out, "  gone: {name}");
    }
    crate::sayln!(out, "slowest: {} journeys recorded in {FILE}", after.len());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(entries: &[(&str, f64)]) -> BTreeMap<String, f64> {
        entries
            .iter()
            .map(|(n, s)| ((*n).to_string(), *s))
            .collect()
    }

    /// Twelve journeys of one second, each `pace` times slower in this run.
    fn run(pace: f64) -> (BTreeMap<String, f64>, BTreeMap<String, f64>) {
        let recorded: BTreeMap<_, _> = (0..12)
            .map(|n| (format!("p::journeys j{n}"), 1.0))
            .collect();
        let ran = recorded.keys().map(|n| (n.clone(), pace)).collect();
        (ran, recorded)
    }

    #[test]
    fn a_slower_journey_fails_and_the_rest_pass() {
        let (mut ran, recorded) = run(1.0);
        assert!(compare(&ran, &recorded).passed());
        ran.insert("p::journeys j3".into(), RATIO + MARGIN + 0.01);
        let verdict = compare(&ran, &recorded);
        assert_eq!(verdict.slower.len(), 1);
        assert!(!verdict.passed());
        assert!(show(&verdict, 12).contains("p::journeys j3 (at most 1.400 s)"));
    }

    #[test]
    fn a_slower_machine_passes_with_a_warning() {
        let (mut ran, recorded) = run(2.0);
        let verdict = compare(&ran, &recorded);
        assert!(verdict.passed());
        assert!(show(&verdict, 12).contains("WARNING: the journeys as a whole take 2.00x"));
        ran.insert("p::journeys j3".into(), 2.0 * RATIO + MARGIN + 0.01);
        assert!(!compare(&ran, &recorded).passed());
        let (ran, recorded) = run(1.0);
        assert!(!show(&compare(&ran, &recorded), 12).contains("WARNING"));
    }

    #[test]
    fn a_few_journeys_say_nothing_about_the_machine() {
        let recorded = times(&[("p::journeys a", 1.0), ("p::journeys b", 1.0)]);
        let ran = times(&[("p::journeys a", 2.0), ("p::journeys b", 2.0)]);
        let verdict = compare(&ran, &recorded);
        assert!((verdict.pace - 1.0).abs() < f64::EPSILON);
        assert_eq!(verdict.slower.len(), 2);
    }

    #[test]
    fn a_journey_without_a_time_fails_and_says_how_to_record_it() {
        let verdict = compare(&times(&[("p::journeys m::new", 0.1)]), &BTreeMap::new());
        assert!(!verdict.passed());
        assert!(show(&verdict, 1).contains("bin/slowest --record m::new"));
    }

    #[test]
    fn the_file_reads_back_and_bad_lines_are_errors() {
        let written = times(&[("p::journeys m::a", 0.005), ("q::journey_x b", 12.25)]);
        assert_eq!(parse(&format(&written)), Ok(written));
        for bad in [
            "fast p::journeys a",
            "0.0 p::journeys a",
            "1.0",
            "1 a b\n2 a b",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn recording_one_changes_only_that_one_at_the_pace_of_the_rest() {
        let (mut ran, mut recorded) = run(2.0);
        recorded.insert("p::journeys gone".into(), 3.0);
        ran.insert("p::journeys j3".into(), 6.0);
        let after = update(&recorded, &ran, "j3").unwrap();
        assert_eq!(after["p::journeys j3"], 3.0);
        assert_eq!(
            (after["p::journeys j4"], after["p::journeys gone"]),
            (1.0, 3.0)
        );
        assert!(changes(&recorded, &after).contains("1.000 -> 3.000 s (+200%)  p::journeys j3"));
        assert!(update(&recorded, &ran, "absent").is_err());
        let all = update(&recorded, &ran, "all").unwrap();
        assert!(changes(&recorded, &all).contains("gone: p::journeys gone"));
    }

    #[test]
    fn a_journey_is_known_by_its_target_not_its_name() {
        let dir = std::env::temp_dir().join(format!("kit-journeys-{}", std::process::id()));
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .arg("-C")
                .arg(&dir)
                .args(args)
                .output();
            assert!(out.unwrap().status.success(), "{args:?}");
        };
        for (package, harness) in [
            ("with", "stilra-journey.workspace = true\n"),
            ("without", ""),
        ] {
            let root = dir.join("packages").join(package);
            std::fs::create_dir_all(root.join("tests/journeys_b")).unwrap();
            let manifest =
                format!("[package]\nname = \"{package}\"\n[dev-dependencies]\n{harness}");
            std::fs::write(root.join("Cargo.toml"), manifest).unwrap();
            for file in [
                "journeys.rs",
                "journey_a.rs",
                "journeys_b/main.rs",
                "journeyish.rs",
                "unit.rs",
            ] {
                std::fs::write(root.join("tests").join(file), "").unwrap();
            }
        }
        git(&["init", "--quiet"]);
        git(&["add", "."]);
        let found = targets(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let expected = ["with::journey_a", "with::journeys", "with::journeys_b"];
        assert_eq!(found, expected.map(str::to_string).into());
    }

    #[test]
    fn every_test_is_in_exactly_one_of_the_two_pairs() {
        let targets = ["p::journeys".to_string(), "q::journey_x".to_string()].into();
        let (only, rest) = filters(&targets);
        assert_eq!(
            only.as_deref(),
            Some("binary_id(=p::journeys) | binary_id(=q::journey_x)")
        );
        assert_eq!(rest, only.map(|only| format!("not ({only})")));
        assert_eq!(filters(&BTreeSet::new()), (None, None));
    }
}
