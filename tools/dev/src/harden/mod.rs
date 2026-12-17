//! Harden workflow detection tools: fuzzing, sanitizers, advisories and the findings ledger.
//!
//! Cargo runs through `tools/scripts/dev/dev` (pinned toolchain) wherever it can; CI installs the
//! same version and runs cargo directly. Nothing here downloads a toolchain. Exit 3 means a required
//! tool or toolchain component is missing: never a silent pass.

mod advisories;
mod fuzz;
mod ledger;
mod parse;
mod sanitize;
mod sources;
#[cfg(test)]
mod tests;

use crate::Command;
use crate::common::{Result, repo};
use std::path::{Path, PathBuf};
use std::process::{Command as Process, Output, Stdio};

pub const COMMANDS: &[Command] = &[
    Command {
        name: "fuzz",
        help: "cargo-fuzz one target on the pinned toolchain: [NAME|all] [--time SECS]; no name lists targets",
        run: fuzz::run,
    },
    Command {
        name: "sanitize",
        help: "ASan test run of CRATE, else Miri on its unsafe modules; exit 3 when neither exists",
        run: sanitize::run,
    },
    Command {
        name: "advisories",
        help: "cargo-deny advisories, licenses, bans: [--db DIR] [--json OUT]; nonzero on unignored findings",
        run: advisories::run,
    },
    Command {
        name: "harden-ledger",
        help: "merge fuzz, sanitizer, cargo-deny, test and audit findings: OUT.md [INPUT...]",
        run: ledger::run,
    },
];

/// Exit code when a required tool or toolchain component is missing.
pub(crate) const MISSING: u8 = 3;
const HOST: &str = "x86_64-unknown-linux-gnu";

/// `<target dir>/harden`: corpora, crashes and sanitizer build directories.
pub(crate) fn work_dir() -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .filter(|value| !value.is_empty())
        .map_or_else(|| repo::root().join(".target"), PathBuf::from);
    target.join("harden")
}

/// The pinned-toolchain wrapper where one can run (Nix, its shell or the cloud tools); else nothing,
/// and the ambient toolchain is used.
fn wrapper() -> Option<PathBuf> {
    let cloud = std::env::var("STILRA_CLOUD_TOOLS").unwrap_or("/workspace/.stilra-tools".into());
    let usable = on_path("nix")
        || std::env::var_os("STILRA_DEV_ENV").is_some()
        || Path::new(&cloud).is_dir();
    usable.then(|| repo::root().join("tools/scripts/dev/dev"))
}

pub(crate) fn on_path(binary: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(binary).is_file()))
}

/// Print how to install `binary` when it is missing.
pub(crate) fn need_tool(binary: &str, hint: &str) -> bool {
    let found = on_path(binary);
    if !found {
        eprintln!("missing tool {binary}: {hint}");
    }
    found
}

pub(crate) fn command(args: &[&str], env: &[(&str, String)]) -> Process {
    let mut process = match wrapper() {
        Some(wrapper) => {
            let mut process = Process::new(wrapper);
            process.args(args);
            process
        }
        None => {
            let mut process = Process::new(args[0]);
            process.args(&args[1..]);
            process
        }
    };
    process
        .current_dir(repo::root())
        .envs(env.iter().map(|(k, v)| (*k, v.as_str())));
    process
}

/// Run with inherited output; the exit code (1 when killed by a signal).
pub(crate) fn status(args: &[&str], env: &[(&str, String)]) -> Result<i32> {
    command(args, env)
        .status()
        .map(|status| status.code().unwrap_or(1))
        .map_err(|error| format!("{}: {error}", args[0]))
}

pub(crate) fn output(args: &[&str], env: &[(&str, String)]) -> Result<Output> {
    command(args, env)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("{}: {error}", args[0]))
}

fn rustc_text(args: &[&str]) -> String {
    let mut full = vec!["rustc"];
    full.extend_from_slice(args);
    output(&full, &[])
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default()
}

/// Stable compilers accept the nightly-only sanitizer and coverage flags with `RUSTC_BOOTSTRAP`.
pub(crate) fn bootstrap_env() -> Vec<(&'static str, String)> {
    if rustc_text(&["--version", "--verbose"]).contains("nightly") {
        Vec::new()
    } else {
        vec![("RUSTC_BOOTSTRAP", "1".into())]
    }
}

/// Whether the pinned sysroot ships the sanitizer runtime (the minimal Nix toolchain does not).
pub(crate) fn has_runtime(name: &str) -> bool {
    let sysroot = rustc_text(&["--print", "sysroot"]);
    let libs = Path::new(&sysroot)
        .join("lib/rustlib")
        .join(HOST)
        .join("lib");
    std::fs::read_dir(libs).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let file = entry.file_name().to_string_lossy().into_owned();
            file.starts_with("librustc") && file.contains(name)
        })
    })
}

pub(crate) fn has_miri() -> bool {
    output(&["cargo", "miri", "--version"], &[]).is_ok_and(|out| out.status.success())
}

/// A flag set for `RUSTFLAGS`: the caller's flags first, then `extra`.
pub(crate) fn rustflags(extra: &str) -> String {
    let current = std::env::var("RUSTFLAGS").unwrap_or_default();
    format!("{current} {extra}").trim().to_owned()
}
