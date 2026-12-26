//! Local gate pass cache: clean source, resolved scope, environment and CPU affinity.
//!
//! Only `gate` writes entries, and only for stages that passed on a tree that stayed clean while
//! the stage ran. Failures are never recorded. The directory lives in the worktree's own
//! `.target`, so another worktree never reads it.

use super::cache_files::{add_external, suite_environment};
use super::scope::branch_changes;
use super::util::{allowed_cpus, now};
use crate::common::git::MAIN_REFS;
use crate::common::sha256::Sha256;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

const ENV_PREFIXES: [&str; 15] = [
    "PATH",
    "JOURNEY_",
    "STILRA_",
    "WM_",
    "RUST",
    "CARGO",
    "LD_",
    "VK_",
    "FONTCONFIG",
    "XDG_DATA_DIRS",
    "XDG_CONFIG_DIRS",
    "XKB",
    "DBUS_TEST",
    "FLOW_",
    "GATE_CPU_SPLIT",
];

pub const LINT_COMMAND: [&str; 3] = ["tools/scripts/dev/stilra-dev", "lint", "lint"];

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;

    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The log crate embeds HEAD, so an identical tree at a new commit is a new build.
fn clean_revision() -> Option<String> {
    if !git(&["status", "--porcelain", "--untracked-files=normal"])?.is_empty() {
        return None;
    }

    git(&["rev-parse", "HEAD^{commit}"])
}

pub fn uname() -> String {
    ["ostype", "hostname", "osrelease", "version"]
        .iter()
        .map(|name| std::fs::read_to_string(format!("/proc/sys/kernel/{name}")).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("|")
}

fn add_host(digest: &mut Sha256, kernel: &str, cpus: &[usize], compiler: &[u8]) {
    digest.update(kernel.as_bytes());
    digest.update(format!("{cpus:?}").as_bytes());
    digest.update(compiler);
}

pub(super) fn environment_key(cpus: &[usize]) -> Option<String> {
    let mut digest = Sha256::default();

    for (name, value) in suite_environment() {
        if ENV_PREFIXES.iter().any(|prefix| name.starts_with(prefix)) {
            digest.update(format!("{name}={value}\0").as_bytes());
        }
    }

    let toolchain = Command::new("rustc").arg("-V").output().ok()?;
    if !toolchain.status.success() {
        return None;
    }
    add_host(&mut digest, &uname(), cpus, &toolchain.stdout);
    let tools = crate::common::repo::root().join(".target/dev-env/tool-digests");
    digest.update(crate::memo::exe_digest(&tools)?.as_bytes());
    add_external(&mut digest).ok()?;

    Some(digest.hex())
}

#[derive(Debug, PartialEq)]
struct Context {
    revision: String,
    environment: String,
    bases: [Option<String>; 2],
    changes: Option<BTreeSet<String>>,
}

impl Context {
    fn current() -> Option<Self> {
        Some(Self {
            revision: clean_revision()?,
            environment: environment_key(&allowed_cpus())?,
            // Lint depends on the resolved base even without --changed.
            bases: MAIN_REFS.map(|reference| git(&["merge-base", reference, "HEAD"])),
            changes: branch_changes(),
        })
    }
}

/// A profile output request applies to this invocation.
pub(super) fn profile_requested() -> bool {
    std::env::var_os("WM_PROFILE").is_some()
}

pub struct GateCache {
    directory: PathBuf,
    context: Option<Context>,
}

impl GateCache {
    pub fn new(directory: PathBuf, enabled: bool) -> GateCache {
        GateCache {
            directory,
            context: (enabled && !profile_requested())
                .then(Context::current)
                .flatten(),
        }
    }

    pub fn enabled(&self) -> bool {
        self.context.is_some()
    }

    fn key(&self, stage: &str, scope: &[&str]) -> String {
        let mut digest = Sha256::default();
        for word in scope {
            digest.update(word.as_bytes());
            digest.update(&[0]);
        }

        digest.update(format!("v2|{:?}|{stage}", self.context).as_bytes());
        digest.hex()
    }

    fn path(&self, stage: &str, key: &str) -> PathBuf {
        self.directory.join(format!("{stage}-{}", &key[..32]))
    }

    /// Seconds of an earlier pass after rechecking its complete context.
    pub fn hit(&self, stage: &str, scope: &[&str]) -> Option<String> {
        if !self.enabled() {
            return None;
        }

        let key = self.key(stage, scope);
        let text = std::fs::read_to_string(self.path(stage, &key)).ok()?;
        let mut lines = text.strip_suffix('\n')?.split('\n');
        if lines.next()? != key {
            return None;
        }

        let seconds = lines.next()?;
        if !seconds
            .parse::<f64>()
            .ok()
            .is_some_and(|s| s.is_finite() && s >= 0.0)
            || lines.next()?.parse::<u64>().is_err()
            || lines.next().is_some()
        {
            return None;
        }

        if Context::current() != self.context {
            return None;
        }

        Some(seconds.to_owned())
    }

    /// Record a pass only if source, selection, tools, environment and CPUs still match.
    pub fn record(&self, stage: &str, scope: &[&str], seconds: f64) -> bool {
        if !self.enabled() || Context::current() != self.context {
            return false;
        }

        let key = self.key(stage, scope);
        let entry = format!("{key}\n{seconds:.1}\n{}\n", now());
        std::fs::create_dir_all(&self.directory)
            .and_then(|()| crate::common::persist::write(&self.path(stage, &key), entry.as_bytes()))
            .is_ok()
    }
}

/// True when `gate` already linted this exact clean tree (lint covers preflight).
pub fn lint_passed(directory: PathBuf) -> bool {
    GateCache::new(directory, true)
        .hit("lint", &LINT_COMMAND)
        .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_sized_cpu_sets_cannot_reuse_each_others_passes() {
        // Cargo adds actively changing build directories to LD_LIBRARY_PATH. Real
        // external inputs are exercised with an isolated environment in tests/gate_cache.rs.
        let key = |cpus: &[usize]| {
            let mut digest = Sha256::default();
            add_host(&mut digest, "Linux", cpus, b"rustc fixture");
            digest.hex()
        };
        assert_eq!(key(&[0, 1]), key(&[0, 1]));
        assert_ne!(key(&[0, 1]), key(&[2, 3]));
    }
}
