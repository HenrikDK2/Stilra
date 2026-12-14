//! Pass cache of the local gate runner: keyed by tree hash and environment, clean trees only.
//!
//! Only `gate` writes entries, and only for stages that passed on a tree that stayed clean while
//! the stage ran. Failures are never recorded. The directory lives in the worktree's own
//! `.target`, so another worktree never reads it.

use super::cache_files::{add_external, suite_environment};
use super::util::{allowed_cpus, now};
use crate::common::sha256::Sha256;
use std::path::PathBuf;
use std::process::Command;

const ENV_PREFIXES: [&str; 14] = [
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
];

pub const LINT_COMMAND: [&str; 3] = ["scripts/dev/stilra-dev", "lint", "lint"];

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;

    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Tree hash of HEAD, or None while the working tree has any change.
pub fn tree_hash() -> Option<String> {
    if !git(&["status", "--porcelain", "--untracked-files=normal"])?.is_empty() {
        return None;
    }

    git(&["rev-parse", "HEAD^{tree}"])
}

pub fn uname() -> String {
    ["ostype", "hostname", "osrelease", "version"]
        .iter()
        .map(|name| std::fs::read_to_string(format!("/proc/sys/kernel/{name}")).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("|")
}

fn environment_key() -> Option<String> {
    let mut digest = Sha256::default();

    for (name, value) in suite_environment() {
        if ENV_PREFIXES.iter().any(|prefix| name.starts_with(prefix)) {
            digest.update(format!("{name}={value}\0").as_bytes());
        }
    }

    let toolchain = Command::new("rustc").arg("-V").output().ok()?.stdout;
    digest.update(uname().as_bytes());
    digest.update(allowed_cpus().len().to_string().as_bytes());
    digest.update(&toolchain);
    add_external(&mut digest).ok()?;

    Some(digest.hex())
}

pub struct GateCache {
    directory: PathBuf,
    tree: Option<String>,
    env: Option<String>,
}

impl GateCache {
    pub fn new(directory: PathBuf, enabled: bool) -> GateCache {
        let tree = if enabled { tree_hash() } else { None };
        let env = tree.as_ref().and_then(|_| environment_key());

        GateCache {
            directory,
            tree,
            env,
        }
    }

    pub fn enabled(&self) -> bool {
        self.tree.is_some() && self.env.is_some()
    }

    fn path(&self, stage: &str, scope: &[&str]) -> PathBuf {
        let mut digest = Sha256::default();
        let key = format!(
            "{:?}|{:?}|{stage}|{}",
            self.tree,
            self.env,
            scope.join("\u{1}")
        );
        digest.update(key.as_bytes());

        self.directory
            .join(format!("{stage}-{}", &digest.hex()[..32]))
    }

    /// Seconds of an earlier pass of this stage on this tree.
    pub fn hit(&self, stage: &str, scope: &[&str]) -> Option<String> {
        if !self.enabled() {
            return None;
        }

        let text = std::fs::read_to_string(self.path(stage, scope)).ok()?;

        text.split_whitespace().next().map(str::to_string)
    }

    /// Record a pass, unless the tree changed while the stage ran.
    pub fn record(&self, stage: &str, scope: &[&str], seconds: f64) -> bool {
        if !self.enabled() || tree_hash() != self.tree {
            return false;
        }

        let _ = std::fs::create_dir_all(&self.directory);
        let entry = format!("{:.1} {}\n", seconds, now());

        std::fs::write(self.path(stage, scope), entry).is_ok()
    }
}

/// True when `gate` already linted this exact clean tree (lint covers preflight).
pub fn lint_passed(directory: PathBuf) -> bool {
    GateCache::new(directory, true)
        .hit("lint", &LINT_COMMAND)
        .is_some()
}
