//! `fuzz [TARGET|all] [--time SECS]`: cargo-fuzz (libFuzzer) targets on the pinned toolchain.
//!
//! Targets live beside the code they cover, in `<crate>/fuzz/fuzz_targets/NAME.rs`. Corpora and
//! crashes stay under `<target dir>/harden/fuzz/NAME/`; `harden-ledger` reads the `crashes`
//! directories. ASan is used only when the sysroot ships its runtime; otherwise the run is
//! coverage-guided with debug assertions and overflow checks, and says so. Exit 0 clean, 1 crash or
//! build failure, 2 usage, 3 a required tool is missing.

use super::{MISSING, bootstrap_env, has_runtime, need_tool, rustflags, status, work_dir};
use crate::common::repo;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const DEFAULT_SECONDS: u64 = 60;

/// Target name to the `fuzz` directory that builds it.
pub fn discover() -> BTreeMap<String, PathBuf> {
    let mut found = BTreeMap::new();
    for top in ["libs", "packages"] {
        let Ok(groups) = std::fs::read_dir(repo::root().join(top)) else {
            continue;
        };
        for group in groups.flatten() {
            for krate in std::fs::read_dir(group.path())
                .into_iter()
                .flatten()
                .flatten()
            {
                let fuzz = krate.path().join("fuzz");
                for source in std::fs::read_dir(fuzz.join("fuzz_targets"))
                    .into_iter()
                    .flatten()
                    .flatten()
                {
                    let path = source.path();
                    if path.extension().is_some_and(|ext| ext == "rs") {
                        let name = path
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        found.insert(name, fuzz.clone());
                    }
                }
            }
        }
    }
    found
}

fn run_target(name: &str, directory: &Path, seconds: u64) -> bool {
    let out = work_dir().join("fuzz").join(name);
    let (corpus, crashes) = (out.join("corpus"), out.join("crashes"));
    if let Err(error) =
        std::fs::create_dir_all(&corpus).and_then(|()| std::fs::create_dir_all(&crashes))
    {
        eprintln!("fuzz {name}: {error}");
        return false;
    }
    let mode = if has_runtime("asan") {
        "address"
    } else {
        "none"
    };
    let shown = directory
        .strip_prefix(repo::root())
        .unwrap_or(directory)
        .display();
    println!("fuzz {name}: sanitizer={mode} time={seconds}s dir={shown}");
    let mut env = bootstrap_env();
    env.push((
        "CARGO_TARGET_DIR",
        work_dir().join("fuzz-build").display().to_string(),
    ));
    env.push(("RUSTFLAGS", rustflags("-Coverflow-checks=on")));
    let (dir, corpus_arg) = (
        directory.display().to_string(),
        corpus.display().to_string(),
    );
    let time = format!("-max_total_time={seconds}");
    let prefix = format!("-artifact_prefix={}/", crashes.display());
    let args = [
        "cargo",
        "fuzz",
        "run",
        "--fuzz-dir",
        &dir,
        "--sanitizer",
        mode,
        name,
        &corpus_arg,
        "--",
        &time,
        &prefix,
    ];
    let code = status(&args, &env).unwrap_or_else(|error| {
        eprintln!("fuzz {name}: {error}");
        1
    });
    let found: Vec<String> = std::fs::read_dir(&crashes)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    if !found.is_empty() {
        println!(
            "fuzz {name}: {} crash file(s) in {}: {}",
            found.len(),
            crashes.display(),
            found[..found.len().min(5)].join(", ")
        );
    }
    code == 0 && found.is_empty()
}

pub fn run(args: &[String]) -> ExitCode {
    let (mut target, mut seconds, mut rest) = (None, DEFAULT_SECONDS, args.iter());
    while let Some(arg) = rest.next() {
        if arg == "--time" {
            match rest
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|v| *v >= 1)
            {
                Some(value) => seconds = value,
                None => {
                    eprintln!("--time needs a whole number of seconds, at least 1");
                    return ExitCode::from(2);
                }
            }
        } else if target.is_none() && !arg.starts_with('-') {
            target = Some(arg.as_str());
        } else {
            eprintln!("usage: just fuzz [TARGET|all] [--time SECS]");
            return ExitCode::from(2);
        }
    }
    let targets = discover();
    let Some(target) = target else {
        for (name, directory) in &targets {
            let shown = directory.strip_prefix(repo::root()).unwrap_or(directory);
            println!("{name}\t{}", shown.display());
        }
        return ExitCode::SUCCESS;
    };
    let names: Vec<&String> = if target == "all" {
        targets.keys().collect()
    } else {
        match targets.get_key_value(target) {
            Some((name, _)) => vec![name],
            None => {
                let known: Vec<&str> = targets.keys().map(String::as_str).collect();
                eprintln!("unknown target {target}; known: {}", known.join(", "));
                return ExitCode::from(2);
            }
        }
    };
    if !need_tool("cargo-fuzz", "cargo install cargo-fuzz --locked") {
        return ExitCode::from(MISSING);
    }
    let results: Vec<bool> = names
        .iter()
        .map(|name| run_target(name, &targets[*name], seconds))
        .collect();
    let clean = results.iter().all(|ok| *ok);
    ExitCode::from(u8::from(!clean))
}
