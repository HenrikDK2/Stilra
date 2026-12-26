//! The cache's side of `test-crates`: list the binaries, key them, skip the hits, record the passes.

use super::test_cache::{self, Binary, Declared};
use crate::common::cargo::Package;
use crate::common::json::Json;
use crate::common::repo;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

mod runtime;

struct Candidate {
    binary: Binary,
    files: Vec<PathBuf>,
}

/// What the cache decided for one invocation.
pub struct Plan {
    /// Binary ids to leave out of the run.
    pub skipped: Vec<String>,
    /// Binaries that run and may be recorded: key and selected test count.
    pending: Vec<(String, Candidate)>,
    context: String,
    request: Vec<String>,
    threads: String,
    /// Selected tests that will run (cacheable or not); 0 means nothing is left to run.
    pub remaining: usize,
    hits: usize,
    tests: usize,
    saved: u64,
}

impl Plan {
    pub fn skipped_ids(&self) -> Vec<&str> {
        self.skipped.iter().map(String::as_str).collect()
    }

    pub fn summary(&self) -> String {
        format!(
            "test-crates: cache hit for {} binaries ({} tests, ~{:.1}s of earlier passing runs); \
             {} tests run; `--no-cache` runs everything",
            self.hits,
            self.tests,
            self.saved as f64 / 1000.0,
            self.remaining
        )
    }

    pub fn hit_any(&self) -> bool {
        self.hits > 0
    }

    /// Record the run's passes. Only a clean exit records, and each binary gets a share of the
    /// wall time proportional to its tests.
    pub fn record(&self, code: i32, elapsed: Duration, packages: &[Package]) {
        let total: usize = self
            .pending
            .iter()
            .map(|(_, candidate)| candidate.binary.tests.len())
            .sum();

        if code != 0 || total == 0 {
            return;
        }
        if runtime::fingerprint(&self.request, &self.threads).as_ref() != Some(&self.context) {
            return;
        }

        for (key, candidate) in &self.pending {
            if keyed(candidate, packages, &self.context).as_ref() == Some(key) {
                let share =
                    elapsed.as_millis() as u64 * candidate.binary.tests.len() as u64 / total as u64;
                test_cache::store(key, share);
            }
        }
    }
}

/// `cargo nextest list` through the sandbox wrapper; stdout is the JSON, stderr shows the build.
pub(super) fn list(command: &[String], threads: Option<&str>) -> Option<Json> {
    let output = sandbox_output(command, threads)?;
    Json::parse(std::str::from_utf8(&output).ok()?).ok()
}

fn sandbox_output(
    command: impl IntoIterator<Item = impl AsRef<OsStr>>,
    threads: Option<&str>,
) -> Option<Vec<u8>> {
    let mut sandbox = Command::new("tools/scripts/dev/sandbox");
    if let Some(threads) = threads {
        sandbox.env("RUST_TEST_THREADS", threads);
    }

    let output = sandbox
        .arg("env")
        .args(command)
        .current_dir(repo::root())
        .stderr(Stdio::inherit())
        .output()
        .ok()?;

    output.status.success().then_some(output.stdout)
}

fn declaration(package: &Package) -> Option<Declared> {
    test_cache::declared(&std::fs::read_to_string(&package.manifest).ok()?)
}

/// Key every binary of `list_command` and decide. `None` (a failed list) means run everything.
pub fn plan(
    request: Vec<String>,
    threads: &str,
    packages: &[Package],
    journeys: bool,
    profile: &str,
) -> Option<Plan> {
    let json = list(&request, Some(threads))?;
    let binaries = test_cache::binaries(&json)?;
    let remaining = binaries.iter().map(|binary| binary.tests.len()).sum();
    let candidates: Vec<_> = binaries
        .into_iter()
        .filter_map(|binary| candidate(&json, binary, packages, journeys, profile))
        .collect();
    if candidates.is_empty() {
        return None;
    }

    let context = runtime::fingerprint(&request, threads)?;
    let mut plan = Plan {
        skipped: Vec::new(),
        pending: Vec::new(),
        context,
        request,
        threads: threads.into(),
        remaining,
        hits: 0,
        tests: 0,
        saved: 0,
    };

    for candidate in candidates {
        let Some(key) = keyed(&candidate, packages, &plan.context) else {
            continue;
        };

        if let Some(millis) = test_cache::lookup(&key) {
            let count = candidate.binary.tests.len();
            plan.skipped.push(candidate.binary.id);
            plan.hits += 1;
            plan.tests += count;
            plan.remaining -= count;
            plan.saved += millis;
        } else {
            plan.pending.push((key, candidate));
        }
    }

    Some(plan)
}

fn candidate(
    json: &Json,
    mut binary: Binary,
    packages: &[Package],
    journeys: bool,
    profile: &str,
) -> Option<Candidate> {
    let package = packages
        .iter()
        .find(|package| package.name == binary.package)?;
    if !test_cache::eligible(&binary, declaration(package).as_ref()) {
        return None;
    }

    binary.path = runtime::worktree_path(&binary.path);
    let files = runtime::artifacts(json, &binary, package, journeys, profile)?;
    Some(Candidate { binary, files })
}

fn keyed(candidate: &Candidate, packages: &[Package], context: &str) -> Option<String> {
    let package = packages
        .iter()
        .find(|package| package.name == candidate.binary.package)?;
    let declared = declaration(package)?;
    if !test_cache::eligible(&candidate.binary, Some(&declared)) {
        return None;
    }

    test_cache::key(
        &candidate.binary,
        &declared,
        package.directory(),
        &candidate.files,
        context,
    )
}
