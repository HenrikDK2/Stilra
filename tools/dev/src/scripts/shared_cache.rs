//! `shared-cache --exports`: build-cache and parallelism settings for the dev wrapper
//! (`eval "$(stilra-dev shared-cache --exports)"`).
//!
//! `STILRA_SCCACHE=1` compiles through sccache so worktrees share compiled dependencies (cache in
//! `$XDG_CACHE_HOME/sccache`, 20G cap); incremental state is off then because sccache cannot cache
//! it. The ruff cache stays out of the repository root. Build and test parallelism is always every
//! core: an inherited `CARGO_BUILD_JOBS` is overridden and test thread counts below it are raised.

use super::env_util::{export, find_in, var};
use crate::common::repo;
use std::process::ExitCode;

/// The settings as `(name, value)` pairs, read through `get` (empty counts as unset) so the dev
/// wrapper can apply them to a child environment without a shell.
pub fn settings(
    get: &dyn Fn(&str) -> Option<String>,
    root: &std::path::Path,
    jobs: usize,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut put = |name: &str, value: String| out.push((name.to_string(), value));
    let path = get("PATH").unwrap_or_default();

    if get("STILRA_SCCACHE").as_deref() == Some("1")
        && find_in(&path, "sccache").is_some()
        && get("RUSTC_WRAPPER").is_none()
    {
        put("RUSTC_WRAPPER", "sccache".into());
        put("CARGO_INCREMENTAL", "0".into());
        let cache = get("XDG_CACHE_HOME")
            .or_else(|| get("HOME").map(|home| format!("{home}/.cache")))
            .unwrap_or_else(|| "/.cache".into());
        put(
            "SCCACHE_DIR",
            get("SCCACHE_DIR").unwrap_or(format!("{cache}/sccache")),
        );
        put(
            "SCCACHE_CACHE_SIZE",
            get("SCCACHE_CACHE_SIZE").unwrap_or_else(|| "20G".into()),
        );
    }

    put(
        "RUFF_CACHE_DIR",
        get("RUFF_CACHE_DIR").unwrap_or_else(|| format!("{}/.target/ruff_cache", root.display())),
    );
    put("CARGO_BUILD_JOBS", jobs.to_string());

    for name in ["NEXTEST_TEST_THREADS", "RUST_TEST_THREADS"] {
        let low = get(name).is_some_and(|value| {
            value.bytes().all(|b| b.is_ascii_digit())
                && value.parse::<usize>().is_ok_and(|count| count < jobs)
        });

        if low {
            put(name, jobs.to_string());
        }
    }

    out
}

pub fn exports(jobs: usize) -> Vec<String> {
    settings(&var, repo::root(), jobs)
        .iter()
        .map(|(name, value)| export(name, value))
        .collect()
}

pub fn run(args: &[String]) -> ExitCode {
    if args != ["--exports"] {
        eprintln!("usage: stilra-dev shared-cache --exports");
        return ExitCode::from(2);
    }

    let jobs = std::thread::available_parallelism().map_or(1, usize::from);
    println!("{}", exports(jobs).join("\n"));
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_core_is_used_and_the_ruff_cache_stays_in_target() {
        let lines = exports(8);

        assert!(lines.contains(&"export CARGO_BUILD_JOBS=8".to_string()));
        assert!(
            lines.iter().any(|line| {
                line.starts_with("export RUFF_CACHE_DIR=") && line.ends_with("/.target/ruff_cache")
            }) || var("RUFF_CACHE_DIR").is_some()
        );
    }
}
