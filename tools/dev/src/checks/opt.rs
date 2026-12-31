//! `opt!` switch lifetimes: every `stilra_sys::opt!("name")` site carries an owner and a start
//! date in a `// opt-switch: owner=NAME since=YYYY-MM-DD [hw-only|untested]` comment on its line
//! or the line above. Standard switches expire after 14 days; `hw-only` and `untested` tags
//! exempt switches that cannot be verified in CI from the 14-day expiry while still checking
//! owner, date, and registry membership. Sites in tests (`#[cfg(test)]` modules, `*tests.rs`,
//! `tests/`) need no tag. Every name at every site (`opt!`, `opt_pick!`, `opt_verify!`,
//! `opt_active!`, `with_opt`) must be in `libs/platform/sys/src/opt/registry.rs`, and every
//! registry name must have a site.
//!
//!   opt list    sites with owner, date, age and lifetime tag
//!   opt lint    report every problem in one run; `ok N switches` when clean

use super::report::finding;
use crate::common::{Result, finish, git};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lifetime {
    Standard,
    HwOnly,
    Untested,
}

impl Lifetime {
    fn label(self) -> Option<&'static str> {
        match self {
            Self::Standard => None,
            Self::HwOnly => Some("[hw-only]"),
            Self::Untested => Some("[untested]"),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Tag {
    owner: String,
    since: i64,
    lifetime: Lifetime,
}

#[derive(Debug, PartialEq)]
struct Site {
    file: String,
    line: usize,
    name: String,
    /// Needs an owner tag: `opt!` or `opt_pick!` outside tests.
    gate: bool,
    tag: Option<Tag>,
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

fn tag_of(line: &str) -> Option<Tag> {
    let rest = line.split_once("//")?.1.split_once(TAG)?.1;
    let (mut owner, mut since, mut lifetime) = (None, None, Lifetime::Standard);

    for token in rest.split_whitespace() {
        if let Some(value) = token.strip_prefix("owner=") {
            if value.is_empty() || owner.replace(value.to_owned()).is_some() {
                return None;
            }
        } else if let Some(value) = token.strip_prefix("since=") {
            if since.replace(days(value)?).is_some() {
                return None;
            }
        } else if token == "hw-only" && lifetime == Lifetime::Standard {
            lifetime = Lifetime::HwOnly;
        } else if token == "untested" && lifetime == Lifetime::Standard {
            lifetime = Lifetime::Untested;
        } else {
            return None;
        }
    }

    Some(Tag {
        owner: owner?,
        since: since?,
        lifetime,
    })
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
    let files = git::files_matching(
        "(opt(_pick|_verify|_active)?!|with_opt)\\(\"",
        &[
            "*.rs",
            ":!libs/platform/sys/src/opt.rs",
            ":!libs/platform/sys/src/opt/",
            ":!tools/dev/src/checks/opt.rs",
            ":!tools/dev/src/checks/opt/",
        ],
    )?;
    let mut sites = Vec::new();
    for file in &files {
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
                &format!("opt!(\"{}\") has no valid owner and date", site.name),
                "add `// opt-switch: owner=NAME since=YYYY-MM-DD [hw-only|untested]` above it",
                DOC,
            )),
            Some(tag) if tag.lifetime == Lifetime::Standard && today - tag.since > MAX_DAYS => out
                .push(finding(
                    &at,
                    "opt-switch-expired",
                    &format!(
                        "opt!(\"{}\") of {} is {} days old (limit {MAX_DAYS})",
                        site.name,
                        tag.owner,
                        today - tag.since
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

fn list_line(site: &Site, now: i64) -> String {
    let (owner, age, suffix) = site
        .tag
        .as_ref()
        .map_or(("-".into(), "-".into(), ""), |tag| {
            (
                tag.owner.clone(),
                (now - tag.since).to_string(),
                tag.lifetime.label().unwrap_or(""),
            )
        });
    if suffix.is_empty() {
        format!(
            "{}:{}\t{}\t{owner}\t{age}d",
            site.file, site.line, site.name
        )
    } else {
        format!(
            "{}:{}\t{}\t{owner}\t{age}d\t{suffix}",
            site.file, site.line, site.name
        )
    }
}

pub fn run(args: &[String]) -> ExitCode {
    finish(match args.first().map(String::as_str) {
        Some("list") => sites().map(|sites| {
            let now = today();
            for site in &sites {
                println!("{}", list_line(site, now));
            }
        }),
        Some("lint") => lint().map(|ok| println!("{ok}")),
        _ => Err("usage: opt list|lint".into()),
    })
}

#[cfg(test)]
mod tests;
