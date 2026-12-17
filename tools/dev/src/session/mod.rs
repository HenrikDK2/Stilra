//! Session-only Nix store cache on ephemeral CI runners: identity and validation (`session-cache`),
//! file:// binary cache import/export (`session-store`) and pruning of substitutable paths
//! (`session-prune`). Failures exit 1 with the message on stderr.

mod cache;
mod json_out;
mod prune;
mod refs;
mod store;
#[cfg(test)]
mod tests;

use crate::Command;
use crate::common::Result;
use std::path::PathBuf;
use std::process::Stdio;

pub const COMMANDS: &[Command] = &[
    Command {
        name: "session-cache",
        help: "session Nix store cache identity and checks: prepare|validate|retain|references",
        run: cache::run,
    },
    Command {
        name: "session-store",
        help: "session Nix store file:// cache: baseline | restore DIR | save DIR",
        run: store::run,
    },
    Command {
        name: "session-prune",
        help: "substitutable session store paths: prune | after-save | after-restore",
        run: prune::run,
    },
];

/// `RUNNER_TEMP`, or the repository-local fallback used outside CI.
fn temp_dir() -> PathBuf {
    std::env::var_os("RUNNER_TEMP").map_or_else(|| PathBuf::from(".target/tmp"), PathBuf::from)
}

/// `RUNNER_TEMP`, which must be set.
fn runner_temp() -> Result<PathBuf> {
    std::env::var_os("RUNNER_TEMP")
        .map(PathBuf::from)
        .ok_or_else(|| "RUNNER_TEMP is not set".to_string())
}

fn required(name: &str) -> Result<String> {
    std::env::var(name).map_err(|_| format!("{name} is not set"))
}

/// Standard output of a command that must succeed, trimmed; its stderr stays visible.
fn command(program: &str, args: &[&str]) -> Result<String> {
    let output = std::process::Command::new(program)
        .args(args)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| format!("{program}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "{program} {} failed: {}",
            args.join(" "),
            output.status
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Run with inherited output; true on exit 0.
fn status(program: &str, args: &[&str]) -> Result<bool> {
    std::process::Command::new(program)
        .args(args)
        .status()
        .map(|status| status.success())
        .map_err(|error| format!("{program}: {error}"))
}

/// Run with inherited output; a non-zero exit is an error.
fn check(program: &str, args: &[&str]) -> Result<()> {
    if status(program, args)? {
        Ok(())
    } else {
        Err(format!("{program} {} failed", args.join(" ")))
    }
}
