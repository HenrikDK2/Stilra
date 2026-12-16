//! `opt!` switch lifetimes: every `stilra_sys::opt!("name")` site carries an owner and a start
//! date in a `// opt-switch: owner=NAME since=YYYY-MM-DD` comment on its line or the line
//! above, and expires after 14 days. Then the old branch and the switch go.
//!
//!   opt list    sites with owner, date and age
//!   opt lint    fail on untagged and expired sites

use super::report::finding;
use crate::common::{Result, finish, process};
use std::process::ExitCode;

const MAX_DAYS: i64 = 14;
const DOC: &str = "docs/agents/PERFORMANCE.md";
const TAG: &str = "opt-switch:";

#[derive(Debug, PartialEq)]
struct Site {
    file: String,
    line: usize,
    name: String,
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

fn site_name(line: &str) -> Option<&str> {
    let start = ["opt!(\"", "opt_pick!(\""]
        .iter()
        .find_map(|key| line.find(key).map(|at| at + key.len()))?;
    let end = line[start..].find('"')?;
    (!line.trim_start().starts_with("//")).then_some(&line[start..start + end])
}

fn scan(file: &str, text: &str) -> Vec<Site> {
    let lines: Vec<&str> = text.lines().collect();
    let mut sites = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Some(name) = site_name(line) else {
            continue;
        };
        let tag = (index.saturating_sub(1)..=index)
            .rev()
            .find_map(|i| tag_of(lines[i]));
        sites.push(Site {
            file: file.to_owned(),
            line: index + 1,
            name: name.to_owned(),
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
            "opt(_pick)?!\\(\"",
            "--",
            "*.rs",
            ":!libs/platform/sys/src/opt.rs",
        ],
    )?;
    let mut sites = Vec::new();
    for file in String::from_utf8_lossy(&output.stdout).split_whitespace() {
        let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        sites.extend(scan(file, &text));
    }
    Ok(sites)
}

fn problems(sites: &[Site], today: i64) -> Vec<String> {
    let mut out = Vec::new();
    for site in sites {
        // perf-ok: per-item string, count bounded by the input list
        let at = format!("{}:{}", site.file, site.line);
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
    out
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
        Some("lint") => sites().and_then(|sites| {
            let found = problems(&sites, today());
            if found.is_empty() {
                Ok(())
            } else {
                Err(found.join("\n"))
            }
        }),
        _ => Err("usage: opt list|lint".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "fn f() {\n    // opt-switch: owner=ann since=2026-12-01\n    if stilra_sys::opt!(\"fast\") {}\n    if opt!(\"bare\") {}\n}\n";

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
        let since = days("2026-12-01").unwrap();
        let fresh = problems(&sites[..1], since + 14);
        assert!(fresh.is_empty());
        let old = problems(&sites[..1], since + 15);
        assert!(old[0].starts_with("a.rs:3 opt-switch-expired:"));
        assert!(old[0].contains("Fix: remove the old branch"));
        assert!(problems(&sites[1..], since)[0].contains("opt-switch-untagged"));
    }
}
