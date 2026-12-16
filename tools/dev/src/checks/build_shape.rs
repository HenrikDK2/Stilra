//! Keep build shapes aligned so alternating build, test and clippy reuse one artifact graph.
//!
//! Cargo fingerprints rustflags, profile and the unified feature set per unit. The flow
//! build, flow test and clippy therefore must agree on the profile, the rustflags and the
//! linker, and flow-build/flow-test on the `stilra-sys/test-switches` feature. `dev-build`
//! is the production shape: it keeps test-switches off (check-test-switches guards
//! shipped binaries) and so lives in its own profile, never sharing units with flow.

use crate::common::{Result, finish, repo};
use std::process::ExitCode;

const FEATURE: &str = "stilra-sys/test-switches";

fn alias(config: &str, name: &str) -> Result<String> {
    let prefix = format!("{name} = ");

    config
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .map(|value| value.trim_matches('"').to_string())
        .ok_or_else(|| format!(".cargo/config.toml: alias {name} missing"))
}

fn flag_value<'a>(command: &'a str, flag: &str) -> Option<&'a str> {
    let mut words = command.split_whitespace();

    words.find(|word| *word == flag)?;
    words.next()
}

fn linker(command: &str) -> Option<&str> {
    command
        .split_once("linker=")
        .map(|(_, rest)| rest.split_whitespace().next().unwrap_or(""))
}

fn rustflags(config: &str) -> Option<String> {
    let line = config.lines().find(|line| line.starts_with("rustflags"))?;
    let list = line.split_once('[')?.1.split_once(']')?.0;

    Some(
        list.replace(['"', ','], "")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
    )
}

fn nix_rustflags(nix: &str) -> Option<String> {
    let line = nix
        .lines()
        .find(|line| line.trim_start().starts_with("RUSTFLAGS ="))?;

    Some(
        line.split('"')
            .nth(1)?
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
    )
}

pub fn check() -> Result<()> {
    let config = std::fs::read_to_string(repo::root().join(".cargo/config.toml"))
        .map_err(|e| format!(".cargo/config.toml: {e}"))?;
    let nix = std::fs::read_to_string(repo::root().join("nix/packages.nix"))
        .map_err(|e| format!("nix/packages.nix: {e}"))?;
    let clippy = std::fs::read_to_string(repo::root().join("tools/dev/src/checks/cargo_runs.rs"))
        .map_err(|e| format!("cargo_runs.rs: {e}"))?;
    let (dev, build, test) = (
        alias(&config, "dev-build")?,
        alias(&config, "flow-build")?,
        alias(&config, "flow-test")?,
    );
    let mut issues = Vec::new();

    if rustflags(&config) != nix_rustflags(&nix) || rustflags(&config).is_none() {
        issues.push("rustflags differ: .cargo/config.toml vs RUSTFLAGS in nix/packages.nix");
    }

    if !(linker(&dev) == linker(&build)
        && linker(&build) == linker(&test)
        && linker(&dev).is_some())
    {
        issues.push("linker differs across dev-build, flow-build and flow-test");
    }

    if flag_value(&build, "--profile") != Some("flow")
        || flag_value(&test, "--profile") != Some("flow")
        || !clippy.contains(r#""--profile", "flow""#)
    {
        issues.push("flow-build, flow-test and clippy must all use --profile flow");
    }

    if flag_value(&build, "--features") != Some(FEATURE)
        || flag_value(&test, "--features") != Some(FEATURE)
    {
        issues.push("flow-build and flow-test must enable stilra-sys/test-switches");
    }

    if dev.contains(FEATURE) || dev.contains("--profile") {
        issues.push("dev-build is the production shape: no test-switches, default profile");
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
