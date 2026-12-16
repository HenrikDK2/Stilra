//! Entry of the perf check: the Rust sources to scan, a parallel scan with the per-file memory of
//! clean contents, and the report.

use super::perf::rules;
use super::perf_cache::{Clean, digest};
use super::report::finding;
use crate::common::{Result, finish, process, repo};
use std::collections::HashSet;
use std::process::ExitCode;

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
        let id = digest(&source);
        if memory.is_some_and(|m| m.knows(id)) {
            clean.push(id);
            continue;
        }
        let hits = rules(&String::from_utf8_lossy(&source)).1;
        clean.extend(hits.is_empty().then_some(id));
        for hit in hits {
            // perf-ok: one short name per hit
            let place = format!("{path}:{}", hit.line + 1);
            issues.push(finding(&place, hit.id, &hit.problem, hit.fix, DOC));
        }
    }
    (issues, clean)
}

pub fn check() -> Result<()> {
    let paths = sources()?;
    let memory = Clean::open();
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    let size = paths.len().div_ceil(workers).max(1);
    let (mut issues, mut clean) = (Vec::new(), HashSet::new());
    std::thread::scope(|scope| {
        let jobs: Vec<_> = paths
            .chunks(size)
            .map(|chunk| scope.spawn(|| scan_files(chunk, memory.as_ref())))
            .collect();
        for job in jobs {
            let (found, ok) = job.join().unwrap_or_default();
            issues.extend(found);
            clean.extend(ok);
        }
    });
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
