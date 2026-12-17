//! `shared-cache --exports`: build-cache and parallelism settings for the dev wrapper
//! (`eval "$(stilra-dev shared-cache --exports)"`).
//!
//! `STILRA_SCCACHE=1` compiles through sccache so worktrees share compiled dependencies (cache in
//! `$XDG_CACHE_HOME/sccache`, 20G cap); incremental state is off then because sccache cannot cache
//! it. The ruff cache stays out of the repository root. Build and test parallelism is always every
//! core: an inherited `CARGO_BUILD_JOBS` is overridden and test thread counts below it are raised.

use super::env_util::{export, find_in, is_set, var};
use crate::common::repo;
use std::process::ExitCode;

pub fn exports(jobs: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let path = std::env::var("PATH").unwrap_or_default();

    if var("STILRA_SCCACHE").as_deref() == Some("1")
        && find_in(&path, "sccache").is_some()
        && !is_set("RUSTC_WRAPPER")
    {
        lines.push(export("RUSTC_WRAPPER", "sccache"));
        lines.push(export("CARGO_INCREMENTAL", "0"));
        let cache = var("XDG_CACHE_HOME")
            .or_else(|| var("HOME").map(|home| format!("{home}/.cache")))
            .unwrap_or_else(|| "/.cache".into());
        lines.push(export(
            "SCCACHE_DIR",
            &var("SCCACHE_DIR").unwrap_or(format!("{cache}/sccache")),
        ));
        lines.push(export(
            "SCCACHE_CACHE_SIZE",
            &var("SCCACHE_CACHE_SIZE").unwrap_or_else(|| "20G".into()),
        ));
    }

    let ruff = var("RUFF_CACHE_DIR")
        .unwrap_or_else(|| format!("{}/.target/ruff_cache", repo::root().display()));
    lines.push(export("RUFF_CACHE_DIR", &ruff));
    lines.push(export("CARGO_BUILD_JOBS", &jobs.to_string()));

    for name in ["NEXTEST_TEST_THREADS", "RUST_TEST_THREADS"] {
        let low = var(name).is_some_and(|value| {
            value.bytes().all(|b| b.is_ascii_digit())
                && value.parse::<usize>().is_ok_and(|count| count < jobs)
        });

        if low {
            lines.push(export(name, &jobs.to_string()));
        }
    }

    lines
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
