//! The cache's side of `test-crates`: list the binaries, key them, skip the hits, record the passes.

use super::test_cache::{self, Binary, Declared};
use crate::common::cargo::Package;
use crate::common::json::Json;
use crate::common::repo;
use std::process::{Command, Stdio};
use std::time::Duration;

/// What the cache decided for one invocation.
pub struct Plan {
    /// Binary ids to leave out of the run.
    pub skipped: Vec<String>,
    /// Binaries that run and may be recorded: key and selected test count.
    pending: Vec<(String, usize)>,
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
    pub fn record(&self, code: i32, elapsed: Duration) {
        let total: usize = self.pending.iter().map(|(_, n)| n).sum();

        if code != 0 || total == 0 {
            return;
        }

        for (key, tests) in &self.pending {
            let share = elapsed.as_millis() as u64 * *tests as u64 / total as u64;
            test_cache::store(key, share);
        }
    }
}

/// `cargo nextest list` through the sandbox wrapper; stdout is the JSON, stderr shows the build.
pub(super) fn list(command: &[String]) -> Option<Json> {
    let output = Command::new("tools/scripts/dev/sandbox")
        .arg("env")
        .args(command)
        .current_dir(repo::root())
        .stderr(Stdio::inherit())
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    Json::parse(&String::from_utf8(output.stdout).ok()?).ok()
}

fn declaration(package: &Package) -> Option<Declared> {
    test_cache::declared(&std::fs::read_to_string(&package.manifest).ok()?)
}

/// Key every binary of `list_command` and decide. `None` (a failed list) means run everything.
pub fn plan(
    list_command: &[String],
    filter_arguments: &[String],
    packages: &[Package],
) -> Option<Plan> {
    let json = list(list_command);
    let json = json?;
    let toolchain = crate::common::process::stdout("rustc", &["-vV"])
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    let context = test_cache::context(filter_arguments, &toolchain);
    let mut plan = Plan {
        skipped: Vec::new(),
        pending: Vec::new(),
        remaining: 0,
        hits: 0,
        tests: 0,
        saved: 0,
    };

    for mut binary in test_cache::binaries(&json) {
        // The sandbox mounts the repository at /workspace; hash the same file from outside.
        if let Ok(inside) = binary.path.strip_prefix("/workspace") {
            binary.path = repo::root().join(inside);
        }

        if binary.tests.is_empty() {
            continue;
        }

        let binary = &binary;

        match keyed(binary, packages, &context) {
            Some(key) => match test_cache::lookup(&key) {
                Some(millis) => {
                    plan.skipped.push(binary.id.clone());
                    plan.hits += 1;
                    plan.tests += binary.tests.len();
                    plan.saved += millis;
                }
                None => {
                    plan.pending.push((key, binary.tests.len()));
                    plan.remaining += binary.tests.len();
                }
            },
            None => plan.remaining += binary.tests.len(),
        }
    }

    Some(plan)
}

fn keyed(binary: &Binary, packages: &[Package], context: &str) -> Option<String> {
    let package = packages.iter().find(|p| p.name == binary.package)?;
    let declared = declaration(package);

    if !test_cache::eligible(binary, declared.as_ref()) {
        return None;
    }

    test_cache::key(binary, declared.as_ref()?, package.directory(), context)
}
