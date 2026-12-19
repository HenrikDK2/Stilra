//! `opt!` switch lifetimes: every `stilra_sys::opt!("name")` site carries an owner and a start
//! date in a `// opt-switch: owner=NAME since=YYYY-MM-DD` comment on its line or the line
//! above, and expires after 14 days. Then the old branch and the switch go. Sites in tests
//! (`#[cfg(test)]` modules, `*tests.rs`, `tests/`) need no tag. Every name at every site
//! (`opt!`, `opt_pick!`, `opt_verify!`, `opt_active!`, `with_opt`) must be in the registry
//! `libs/platform/sys/src/opt/registry.rs`, and every registry name must have a site.
//!
//!   opt list    sites with owner, date and age
//!   opt lint    report every problem in one run; `ok N switches` when clean

use super::report::finding;
use crate::common::{Result, finish, process};
use std::collections::BTreeSet;
use std::process::ExitCode;

const MAX_DAYS: i64 = 14;
const DOC: &str = "docs/development/stress-loop.md";
const TAG: &str = "opt-switch:";
const REGISTRY: &str = "libs/platform/sys/src/opt/registry.rs";
/// Macro openers that name a switch; the first two need an owner tag outside tests.
const KEYS: [&str; 5] = [
    "opt!(\"",
    "opt_pick!(\"",
    "opt_verify!(\"",
    "opt_active!(\"",
    "with_opt(\"",
];

#[derive(Debug, PartialEq)]
struct Site {
    file: String,
    line: usize,
    name: String,
    /// Needs an owner tag: `opt!` or `opt_pick!` outside tests.
    gate: bool,
    tag: Option<(String, i64)>,
}

/// Days since 1970-01-01 of a `YYYY-MM-DD` date.
fn days(date: &str) -> Option<i64> {
    let mut parts = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

fn today() -> i64 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    (secs / 86_400) as i64
}

fn tag_of(line: &str) -> Option<(String, i64)> {
    let rest = line.split_once("//")?.1.split_once(TAG)?.1;
    let field = |key: &str| {
        rest.split_whitespace()
            .find_map(|word| word.strip_prefix(key))
    };
    Some((field("owner=")?.to_owned(), days(field("since=")?)?))
}

/// The switch name on `line` and whether the opener is a gate (`opt!`, `opt_pick!`).
fn site_name(line: &str) -> Option<(&str, bool)> {
    if line.trim_start().starts_with("//") {
        return None;
    }
    let (index, at) = KEYS
        .iter()
        .enumerate()
        .filter_map(|(i, key)| line.find(key).map(|at| (i, at + key.len())))
        .min_by_key(|&(_, at)| at)?;
    let end = line[at..].find('"')?;
    Some((&line[at..at + end], index < 2))
}

/// Whether the whole file is test code by its path.
fn test_file(file: &str) -> bool {
    let stem = file.rsplit('/').next().unwrap_or(file);
    stem.trim_end_matches(".rs").ends_with("tests") || file.contains("/tests/")
}

/// First line index of a `#[cfg(test)] mod` at column 0; everything after counts as test code.
fn test_from(lines: &[&str]) -> usize {
    (0..lines.len())
        .find(|&i| {
            lines[i] == "#[cfg(test)]"
                && lines[i + 1..]
                    .iter()
                    .take(2)
                    .any(|l| l.starts_with("mod ") || l.starts_with("pub mod "))
        })
        .unwrap_or(usize::MAX)
}

fn scan(file: &str, text: &str) -> Vec<Site> {
    let lines: Vec<&str> = text.lines().collect();
    let tests = test_file(file);
    let from = test_from(&lines);
    let mut sites = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Some((name, gate)) = site_name(line) else {
            continue;
        };
        let tag = (index.saturating_sub(1)..=index)
            .rev()
            .find_map(|i| tag_of(lines[i]));
        sites.push(Site {
            file: file.to_owned(),
            line: index + 1,
            name: name.to_owned(),
            gate: gate && !tests && index < from,
            tag,
        });
    }
    sites
}

fn sites() -> Result<Vec<Site>> {
    let output = process::capture(
        "git",
        &[
            "grep",
            "-lE",
            "(opt(_pick|_verify|_active)?!|with_opt)\\(\"",
            "--",
            "*.rs",
            ":!libs/platform/sys/src/opt.rs",
            ":!libs/platform/sys/src/opt/",
            ":!tools/dev/src/checks/opt.rs",
        ],
    )?;
    let mut sites = Vec::new();
    for file in String::from_utf8_lossy(&output.stdout).split_whitespace() {
        let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        sites.extend(scan(file, &text));
    }
    Ok(sites)
}

/// The names listed in the registry source: the quoted lines of its `KNOWN` array.
fn registry_names(text: &str) -> Vec<String> {
    let body = text
        .split_once("pub const KNOWN")
        .map_or("", |(_, rest)| rest);
    let body = body.split_once("];").map_or(body, |(list, _)| list);
    body.lines()
        .filter_map(|line| line.trim().strip_prefix('"')?.strip_suffix("\","))
        .map(str::to_owned)
        .collect()
}

fn problems(sites: &[Site], registry: &BTreeSet<String>, today: i64) -> Vec<String> {
    let mut out = Vec::new();
    for site in sites {
        // perf-ok: per-item string, count bounded by the input list
        let at = format!("{}:{}", site.file, site.line);
        if !registry.contains(&site.name) {
            out.push(finding(
                &at,
                "opt-switch-unknown",
                &format!("switch \"{}\" is not in the registry", site.name),
                &format!("fix the spelling or add the name to {REGISTRY}"),
                DOC,
            ));
        }
        if !site.gate {
            continue;
        }
        match &site.tag {
            None => out.push(finding(
                &at,
                "opt-switch-untagged",
                &format!("opt!(\"{}\") has no owner and date", site.name),
                "add `// opt-switch: owner=NAME since=YYYY-MM-DD` above it",
                DOC,
            )),
            Some((owner, since)) if today - since > MAX_DAYS => out.push(finding(
                &at,
                "opt-switch-expired",
                &format!(
                    "opt!(\"{}\") of {owner} is {} days old (limit {MAX_DAYS})",
                    site.name,
                    today - since
                ),
                "remove the old branch",
                DOC,
            )),
            Some(_) => {}
        }
    }
    let used: BTreeSet<&str> = sites.iter().map(|s| s.name.as_str()).collect();
    for name in registry.iter().filter(|n| !used.contains(n.as_str())) {
        out.push(finding(
            REGISTRY,
            "opt-switch-unused",
            &format!("registry name \"{name}\" has no site"),
            "remove it from the registry with its last site",
            DOC,
        ));
    }
    out
}

fn registry() -> Result<BTreeSet<String>> {
    let text = std::fs::read_to_string(REGISTRY).map_err(|e| format!("{REGISTRY}: {e}"))?;
    let names = registry_names(&text);
    if names.is_empty() {
        return Err(format!("{REGISTRY}: no names found in KNOWN"));
    }
    Ok(names.into_iter().collect())
}

/// Every problem in one run, or `ok N switches`.
fn lint() -> Result<String> {
    let registry = registry()?;
    let found = problems(&sites()?, &registry, today());
    if found.is_empty() {
        Ok(format!("ok {} switches", registry.len()))
    } else {
        Err(found.join("\n"))
    }
}

pub fn run(args: &[String]) -> ExitCode {
    finish(match args.first().map(String::as_str) {
        Some("list") => sites().map(|sites| {
            for site in &sites {
                let (owner, age) = site
                    .tag
                    .as_ref()
                    .map_or(("-".into(), "-".into()), |(o, s)| {
                        (o.clone(), (today() - s).to_string())
                    });
                println!(
                    "{}:{}\t{}\t{owner}\t{age}d",
                    site.file, site.line, site.name
                );
            }
        }),
        Some("lint") => lint().map(|ok| println!("{ok}")),
        _ => Err("usage: opt list|lint".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "fn f() {\n    // opt-switch: owner=ann since=2026-12-01\n    if stilra_sys::opt!(\"fast\") {}\n    if opt!(\"bare\") {}\n}\n";

    fn names(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn dates_and_tags() {
        assert_eq!(days("1970-01-02"), Some(1));
        assert_eq!(days("2026-12-16"), Some(20_803));
        let sites = scan("a.rs", TEXT);
        assert_eq!(sites.len(), 2);
        assert_eq!(
            sites[0].tag,
            Some(("ann".into(), days("2026-12-01").unwrap()))
        );
        assert_eq!(sites[1].tag, None);
    }

    #[test]
    fn expiry_after_fourteen_days() {
        let sites = scan("a.rs", TEXT);
        let all = names(&["fast", "bare"]);
        let since = days("2026-12-01").unwrap();
        let fresh = problems(&sites[..1], &names(&["fast"]), since + 14);
        assert!(fresh.is_empty());
        let old = problems(&sites[..1], &names(&["fast"]), since + 15);
        assert!(old[0].starts_with("a.rs:3 opt-switch-expired:"));
        assert!(old[0].contains("Fix: remove the old branch"));
        assert!(problems(&sites[1..], &all, since)[0].contains("opt-switch-untagged"));
    }

    #[test]
    fn unknown_unused_and_all_problems_at_once() {
        let text = "fn f() {\n    let a = opt!(\"tpyo\");\n    opt_active!(\"fast\");\n}\n";
        let sites = scan("a.rs", text);
        let found = problems(&sites, &names(&["fast", "idle"]), 0);
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(found.iter().any(|f| f.contains("opt-switch-unknown")));
        assert!(found.iter().any(|f| f.contains("opt-switch-untagged")));
        assert!(found.iter().any(|f| f.contains("opt-switch-unused")));
    }

    #[test]
    fn active_and_test_sites_need_no_tag() {
        let text = "fn f() { opt_active!(\"fast\"); }\n#[cfg(test)]\nmod tests {\n    fn t() { opt!(\"fast\"); }\n    fn u() { with_opt(\"fast\", true, || ()); }\n}\n";
        let sites = scan("a.rs", text);
        assert_eq!(sites.len(), 3);
        assert!(problems(&sites, &names(&["fast"]), 0).is_empty());
        let in_tests_file = scan("x/a_tests.rs", "fn t() { opt!(\"fast\"); }\n");
        assert!(problems(&in_tests_file, &names(&["fast"]), 0).is_empty());
    }

    #[test]
    fn registry_lines_are_parsed() {
        let text = "pub const KNOWN: &[&str] = &[\n    \"a\",\n    \"b-c\",\n];\nfn x() { \"z\", }";
        assert_eq!(registry_names(text), ["a", "b-c"]);
    }
}
