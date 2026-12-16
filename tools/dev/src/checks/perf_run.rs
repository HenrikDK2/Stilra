//! Entry of the perf check: the Rust sources to scan, a parallel scan with the per-file memory of
//! clean contents, and the report.

use super::perf::rules;
use super::perf_cache::{Clean, digest};
use super::report::finding;
use crate::common::{Result, finish, process, repo};
use std::collections::HashSet;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};

const DOC: &str = "docs/agents/PERFORMANCE.md#static-check";

fn sources() -> Result<Vec<String>> {
    let listing = process::stdout(
        "git",
        &[
            "ls-files",
            "--",
            "libs/**/*.rs",
            "packages/**/*.rs",
            "tools/**/*.rs",
        ],
    )?;
    Ok(String::from_utf8_lossy(&listing)
        .lines()
        .filter(|p| {
            !["/tests/", "/benches/", "/examples/"]
                .iter()
                .any(|d| p.contains(d))
        })
        .filter(|p| !p.rsplit('/').next().unwrap_or(p).contains("test"))
        .map(str::to_string)
        .collect())
}

/// Findings of `paths` and the digests of the contents that had none.
fn scan_files(paths: &[String], memory: Option<&Clean>) -> (Vec<String>, Vec<u128>) {
    let (mut issues, mut clean) = (Vec::new(), Vec::new());
    for path in paths {
        let Ok(source) = std::fs::read(repo::root().join(path)) else {
            continue;
        };
        // Without a memory nothing is remembered: skip hashing.
        let id = memory.map_or(0, |_| digest(&source));
        if memory.is_some_and(|m| m.knows(id)) {
            clean.push(id);
            continue;
        }
        let hits = rules(&String::from_utf8_lossy(&source)).1;
        clean.extend((memory.is_some() && hits.is_empty()).then_some(id));
        for hit in hits {
            // perf-ok: one short name per hit
            let place = format!("{path}:{}", hit.line + 1);
            issues.push(finding(&place, hit.id, &hit.problem, hit.fix, DOC));
        }
    }
    (issues, clean)
}

/// Files per grab of a worker: small enough to balance the load, large enough to be cheap.
const BATCH: usize = 8;

pub fn check() -> Result<()> {
    let paths = sources()?;
    let memory = Clean::open();
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    let batches: Vec<&[String]> = paths.chunks(BATCH).collect();
    let next = AtomicUsize::new(0);
    let mut results = Vec::new();
    let mut clean = HashSet::new();
    std::thread::scope(|scope| {
        let jobs: Vec<_> = (0..workers.min(batches.len()))
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let at = next.fetch_add(1, Ordering::Relaxed);
                        let Some(batch) = batches.get(at) else {
                            break;
                        };
                        let (issues, ok) = scan_files(batch, memory.as_ref());
                        done.push((at, issues, ok));
                    }
                    done
                })
            })
            .collect();
        for job in jobs {
            for (at, issues, ok) in job.join().unwrap_or_default() {
                results.push((at, issues));
                clean.extend(ok);
            }
        }
    });
    results.sort_by_key(|(at, _)| *at);
    let issues: Vec<String> = results.into_iter().flat_map(|(_, issues)| issues).collect();
    if let Some(memory) = &memory {
        memory.save(&clean);
    }
    if issues.is_empty() {
        Ok(())
    } else {
        Err(issues.join("\n"))
    }
}

pub fn run(_args: &[String]) -> ExitCode {
    finish(check())
}
