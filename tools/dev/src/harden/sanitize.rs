//! `sanitize CRATE`: ASan test run when the sysroot ships its runtime, else Miri on the modules
//! that contain `unsafe`, else exit 3 naming what is missing (no unpinned toolchain is fetched).
//!
//! The first line printed is `sanitize MODE crate=...` so reports say which mode ran. UBSan is not a
//! Rust sanitizer: checked arithmetic and Miri cover that class. Exit 0 clean, 1 findings, 2 usage,
//! 3 no mode available.

use super::{HOST, MISSING, bootstrap_env, has_miri, has_runtime, rustflags, status, work_dir};
use crate::common::cargo;
use crate::common::rx::re;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn crate_dir(name: &str) -> Option<PathBuf> {
    cargo::packages()
        .ok()?
        .into_iter()
        .find(|p| p.name == name)
        .map(|p| p.directory().to_path_buf())
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// Module paths (`a::b`) of source files with a non-comment `unsafe`; Miri test filters.
pub fn unsafe_modules(directory: &Path) -> Vec<String> {
    let src = directory.join("src");
    let mut files = Vec::new();
    collect(&src, &mut files);
    files.sort();
    let mut modules = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        if !text
            .lines()
            .any(|line| !line.trim_start().starts_with("//") && re(r"\bunsafe\b").is_match(line))
        {
            continue;
        }
        let relative = file.strip_prefix(&src).unwrap_or(&file).with_extension("");
        let mut parts: Vec<String> = relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        if matches!(
            parts.last().map(String::as_str),
            Some("lib" | "main" | "mod")
        ) {
            parts.pop();
        }
        modules.push(parts.join("::"));
    }
    modules
}

fn run_asan(krate: &str) -> i32 {
    println!("sanitize asan crate={krate}");
    let flags = rustflags("-Zsanitizer=address -Cdebug-assertions=on -Coverflow-checks=on");
    let mut env = bootstrap_env();
    env.push(("RUSTFLAGS", flags.clone()));
    env.push(("RUSTDOCFLAGS", flags));
    env.push((
        "CARGO_TARGET_DIR",
        work_dir().join("asan-build").display().to_string(),
    ));
    status(
        &[
            "cargo", "test", "--target", HOST, "-p", krate, "--lib", "--tests",
        ],
        &env,
    )
    .unwrap_or(1)
}

fn run_miri(krate: &str, directory: &Path) -> i32 {
    let modules = unsafe_modules(directory);
    println!(
        "sanitize miri crate={krate} modules={}",
        if modules.is_empty() {
            "(none)".into()
        } else {
            modules.join(",")
        }
    );
    if modules.is_empty() {
        println!("no module with `unsafe`: nothing for Miri to check");
        return 0;
    }
    let env = [
        ("MIRIFLAGS", "-Zmiri-disable-isolation".to_owned()),
        (
            "CARGO_TARGET_DIR",
            work_dir().join("miri-build").display().to_string(),
        ),
    ];
    let mut code = 0;
    for module in modules {
        let mut args = vec!["cargo", "miri", "test", "-p", krate, "--lib", "--"];
        if !module.is_empty() {
            args.push(&module);
        }
        let result = status(&args, &env).unwrap_or(1);
        code = if code == 0 { result } else { code };
    }
    code
}

pub fn run(args: &[String]) -> ExitCode {
    let [krate] = args else {
        eprintln!("usage: just sanitize CRATE");
        return ExitCode::from(2);
    };
    if krate.starts_with('-') {
        eprintln!("usage: just sanitize CRATE");
        return ExitCode::from(2);
    }
    let Some(directory) = crate_dir(krate) else {
        eprintln!("unknown workspace crate {krate}");
        return ExitCode::from(2);
    };
    let code = if has_runtime("asan") {
        run_asan(krate)
    } else if has_miri() {
        run_miri(krate, &directory)
    } else {
        eprintln!(
            "sanitize unavailable crate={krate}: the pinned toolchain has no ASan runtime (librustc-*asan) \
             and no miri component; add the component to nix/rust-toolchain.toml (owner decision) or run on \
             a toolchain that ships them."
        );
        return ExitCode::from(MISSING);
    };
    ExitCode::from(u8::from(code != 0))
}
