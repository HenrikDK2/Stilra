//! Keep build shapes aligned so alternating build, test and clippy reuse one artifact graph.
//!
//! Cargo fingerprints rustflags, profile and the unified feature set per unit. Builds, tests
//! and clippy therefore all use the one development profile (`dev`): no alias or clippy run
//! names another profile, and no `[profile.flow]` remains. The linker is set once for the
//! target, never per alias. Development builds resolve features for the whole workspace, so
//! test-only features are on in every one; the aliases name `stilra-sys/test-switches` too, so a
//! stable Cargo, which ignores the resolver setting, builds the same shape. Release paths set
//! `CARGO_RESOLVER_FEATURE_UNIFICATION=package` (check-test-switches guards shipped binaries).
//!
//! A Nix build shape needs its sources: every relative path a `.nix` file names must exist.

use super::nix_paths;
use crate::common::{Result, finish, repo};
use std::process::ExitCode;

const FEATURE: &str = "stilra-sys/test-switches";
const UNIFY: &str =
    "[unstable]\nfeature-unification = true\n\n[resolver]\nfeature-unification = \"workspace\"";
const LINKER: &str =
    "[target.x86_64-unknown-linux-gnu]\nlinker = \"tools/scripts/dev/mold-linker\"";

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

fn read(path: &str) -> Result<String> {
    std::fs::read_to_string(repo::root().join(path)).map_err(|e| format!("{path}: {e}"))
}

pub fn check() -> Result<()> {
    let config = read(".cargo/config.toml")?;
    let nix = read("nix/packages.nix")?;
    let clippy = read("tools/dev/src/checks/cargo_runs.rs")?;
    let manifest = read("Cargo.toml")?;
    let (dev, build, test) = (
        alias(&config, "dev-build")?,
        alias(&config, "flow-build")?,
        alias(&config, "flow-test")?,
    );
    let aliases = [&dev, &build, &test];
    let mut issues = Vec::new();
    let missing = nix_paths::check()?;

    issues.extend(missing.iter().map(String::as_str));

    if rustflags(&config) != nix_rustflags(&nix) || rustflags(&config).is_none() {
        issues.push("rustflags differ: .cargo/config.toml vs RUSTFLAGS in nix/packages.nix");
    }

    if !config.contains(LINKER) || aliases.iter().any(|a| a.contains("linker")) {
        issues.push("set mold-linker once in [target.x86_64-unknown-linux-gnu], never per alias");
    }

    if aliases.iter().any(|a| a.contains("--profile"))
        || clippy.contains(r#""--profile""#)
        || config.contains("[profile.")
        || manifest.contains("[profile.flow")
    {
        issues
            .push("builds, tests and clippy share the dev profile: no --profile, no flow profile");
    }

    if aliases
        .iter()
        .any(|a| flag_value(a, "--features") != Some(FEATURE))
    {
        issues.push("dev-build, flow-build and flow-test must enable stilra-sys/test-switches");
    }

    if !config.contains(UNIFY) {
        issues.push("development builds unify features workspace-wide ([resolver] in config)");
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
