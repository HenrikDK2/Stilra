//! `shared-cache --exports`: build-cache and parallelism settings for the dev wrapper
//! (`eval "$(stilra-dev shared-cache --exports)"`).
//!
//! `STILRA_SCCACHE=deps` keeps incremental edits local and caches plain registry libraries.
//! `STILRA_SCCACHE=1` compiles through sccache so worktrees share compiled dependencies (cache in
//! `$XDG_CACHE_HOME/sccache`, 20G cap); incremental state is off then because sccache cannot cache
//! it. Build and test parallelism is always every
//! core: an inherited `CARGO_BUILD_JOBS` is overridden and test thread counts below it are raised.

use super::env_util::{export, find_in, var};
use std::process::ExitCode;

/// Keep compiler overrides intact. Host launchers unset this wrapper before
/// validating their tools, and packaged releases do not use this environment.
pub fn dependency_wrapper(get: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let custom = [
        "RUSTC",
        "RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER",
        "CARGO_BUILD_RUSTC",
        "CARGO_BUILD_RUSTC_WRAPPER",
        "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
    ];

    if get("STILRA_SCCACHE").as_deref() != Some("deps")
        || custom.iter().any(|key| get(key).is_some())
        || find_in(&get("PATH")?, "sccache").is_none()
    {
        return None;
    }

    let wrapper = crate::common::repo::root().join("tools/scripts/dev/cache-deps");
    super::env_util::is_executable(&wrapper).then(|| wrapper.display().to_string())
}

/// The settings as `(name, value)` pairs, read through `get` (empty counts as unset) so the dev
/// wrapper can apply them to a child environment without a shell.
pub fn settings(get: &dyn Fn(&str) -> Option<String>, jobs: usize) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut put = |name: &str, value: String| out.push((name.to_string(), value));
    let path = get("PATH").unwrap_or_default();

    if let Some(wrapper) = dependency_wrapper(get) {
        put("RUSTC_WRAPPER", wrapper);
    } else if get("STILRA_SCCACHE").as_deref() == Some("1")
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
    settings(&var, jobs)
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
    fn every_core_is_used() {
        let lines = exports(8);

        assert!(lines.iter().any(|line| line == "export CARGO_BUILD_JOBS=8"));
    }
}
