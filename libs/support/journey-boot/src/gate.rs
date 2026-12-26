//! `journey-boot gate [--full] [NAME...]`: the tier-2 cases the merge gate runs, one fresh
//! sandbox each. Without names: every per-merge case (`--full` adds the full-suite-only ones).
//! A failure prints `journey-boot: NAME FAILED: <first line>`.

use crate::host::Host;
use crate::proflogs::{CASES, FULL_SUITE_ONLY};
use crate::{appsmisc, greeter_login, lock_idle, proflogs};
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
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

/// Cases run at once: `JOURNEY_BOOT_JOBS`, else one per two CPUs and per 3 GiB of memory
/// (each case boots a compositor and its apps), at least one.
fn headroom(root: &std::path::Path, group: &std::path::Path) -> io::Result<u64> {
    let mut free = u64::MAX;
    let number = |text: &str| text.trim().parse::<u64>().map_err(io::Error::other);
    for dir in group.ancestors().take_while(|d| d.starts_with(root)) {
        let limit = match std::fs::read_to_string(dir.join("memory.max")) {
            Ok(value) => value,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        if limit.trim() != "max" {
            let used = std::fs::read_to_string(dir.join("memory.current"))?;
            free = free.min(number(&limit)?.saturating_sub(number(&used)?));
        }
    }
    Ok(free)
}
fn memory() -> io::Result<u64> {
    let root = std::path::Path::new("/sys/fs/cgroup");
    let membership = std::fs::read_to_string("/proc/self/cgroup")?;
    let group = membership
        .lines()
        .find_map(|s| s.strip_prefix("0::/"))
        .unwrap_or("");
    let path = if group.split('/').any(|s| s == "..") {
        root.to_owned()
    } else {
        root.join(group)
    };

    let host = std::fs::read_to_string("/proc/meminfo")?;
    let kib = host
        .lines()
        .find_map(|line| line.strip_prefix("MemAvailable:"))
        .and_then(|rest| rest.split_whitespace().next()?.parse::<u64>().ok())
        .ok_or_else(|| io::Error::other("missing MemAvailable"))?;
    Ok(kib.saturating_mul(1024).min(headroom(root, &path)?))
}

fn jobs() -> usize {
    if let Some(jobs) = std::env::var("JOURNEY_BOOT_JOBS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
    {
        return jobs.max(1);
    }

    let cpus = std::thread::available_parallelism().map_or(1, usize::from);
    let gib = (memory().unwrap_or_else(|e| {
        eprintln!("journey-boot memory unavailable: {e}");
        0
    }) >> 30) as usize;
    (cpus / 2).min(gib / 3).max(1)
}

/// Runs every case on a bounded pool, printing each result as it ends; the failure count.
fn run_all(host: &Host, list: &[String]) -> usize {
    let next = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let workers = jobs().min(list.len().max(1));

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(name) = list.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let started = Instant::now();

                    match run_one(host, name) {
                        Ok(_) => println!(
                            "journey-boot: {name} ok {} ms",
                            started.elapsed().as_millis()
                        ),
                        Err(error) => {
                            failed.fetch_add(1, Ordering::Relaxed);
                            let first = error.to_string();
                            println!(
                                "journey-boot: {name} FAILED: {}",
                                first.lines().next().unwrap_or("")
                            );
                            eprintln!("{error}");
                        }
                    }
                }
            });
        }
    });

    failed.into_inner()
}

/// Run `requested` (or the default set); true when every case passed.
fn examples(list: &[String]) -> bool {
    list.iter().any(|name| name == crate::dmabuf::CASE.name)
}
fn select(list: &mut Vec<String>, available: impl Fn(&str) -> bool) -> usize {
    let count = list.len();
    list.retain(|name| available(name));
    count - list.len()
}

pub fn run(requested: &[String], full: bool) -> io::Result<bool> {
    let mut host = Host::from_env(&std::env::current_dir()?)?;
    let known = names(true);

    let mut list: Vec<String> = if requested.is_empty() {
        names(full).into_iter().map(str::to_owned).collect()
    } else {
        requested.to_vec()
    };
    for name in &list {
        if !known.contains(&name.as_str()) {
            return Err(io::Error::other(format!("no tier-2 case {name}")));
        }
    }

    let skipped = select(&mut list, crate::dmabuf::available);
    if skipped > 0 {
        println!("journey-boot: {skipped} skipped");
    }
    if list.is_empty() {
        return Ok(skipped > 0);
    }

    let _snapshot = if examples(&list) {
        host.snapshot_binaries()?
    } else {
        host.snapshot_selected(false)?
    };
    let failed = run_all(&host, &list);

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

#[test]
fn memory_headroom_constrains_jobs_and_selection_skips_examples() {
    let root = stilra_test::Sandbox::new("memory");
    let child = root.create_dir("child");
    std::fs::write(root.join("memory.max"), (8u64 << 30).to_string()).unwrap();
    std::fs::write(root.join("memory.current"), (5u64 << 30).to_string()).unwrap();
    std::fs::write(child.join("memory.max"), "max").unwrap();
    assert_eq!(headroom(root.path(), &child).unwrap(), 3u64 << 30);
    assert!(!examples(&["logs".into()]));
    assert!(examples(&["dmabuf-rgba".into()]));
}
#[test]
fn optional_skips_never_count_as_passes() {
    let mut list = vec!["logs".to_owned(), "dmabuf-rgba".to_owned()];
    assert_eq!(select(&mut list, |name| name == "logs"), 1);
    assert_eq!(list, ["logs"]);
}
