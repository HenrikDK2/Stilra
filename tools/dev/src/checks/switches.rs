//! Fail when a test switch can reach a shipped binary.
//!
//! Test switches (WM_TEST_* and the other test-only environment overrides, the virtual clock,
//! the test-control global) exist only in builds with stilra-sys feature `test-switches`
//! (libs/platform/sys/runtime/src/test_switch.rs). Two scans:
//!
//!   check-test-switches                 source: every switch literal in shipped crate sources
//!                                       sits inside test_var!/test_string!/fixture_var! or a
//!                                       feature-gated module (lint)
//!   check-test-switches --release       build the nix-shipped crates (`cargo build --release
//!                                       -p ...` from nix/packages.nix, no features) into
//!                                       .target/rel and scan their binaries
//!   check-test-switches --binaries F... scan existing binaries
//!   check-test-switches --self-test     prove both scans fail on a planted violation
//!
//! Switch names come from the sources themselves: every literal passed to the macros, plus any
//! WM_TEST_* string, STILRA_VCLOCK and STILRA_TEST_CONTROL_SECRET.

use super::switches_bin::{FIXED, PREFIX, binary_problems, is_name_byte, release_binaries};
use crate::common::rx::re;
use crate::common::{Result, finish, process, repo};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Harness crates, tests and benches never ship; gated modules compile only with the feature.
const GIT_ARGS: &[&str] = &[
    "grep",
    "-l",
    "",
    "--",
    "packages/**/*.rs",
    "libs/**/*.rs",
    ":!**/tests/**",
    ":!**/examples/**",
    ":!**/benches/**",
    ":!libs/support/**",
    ":!packages/stilra-wm/bench/**",
];
const GATED: &[&str] = &[
    "libs/platform/sys/src/opt.rs",
    "libs/platform/sys/runtime/src/vclock.rs",
    "libs/platform/sys/runtime/src/vclock/",
    "packages/stilra-wm/main/src/testing/",
    "packages/stilra-wm/main/src/handlers/test_control",
];

/// A source file: repo-relative name and text.
type Source = (String, String);

fn is_always(name: &str) -> bool {
    FIXED.contains(&name)
        || name
            .strip_prefix(PREFIX)
            .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(is_name_byte))
}

fn read(path: &Path) -> String {
    String::from_utf8_lossy(&std::fs::read(path).unwrap_or_default()).into_owned()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();

        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// All sources for macro discovery and the length of the shipped prefix to lint.
fn sources() -> Result<(Vec<Source>, usize)> {
    let output = process::capture("git", GIT_ARGS)?;
    let mut all: Vec<Source> = String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .map(|name| (name.to_string(), read(&repo::root().join(name))))
        .collect();
    let mut support = Vec::new();

    rust_files(&repo::root().join("libs/support"), &mut support);

    let extra = support.iter().map(|path| (String::new(), read(path)));
    let shipped = all.len();
    all.extend(extra);

    Ok((all, shipped))
}

/// Names passed to the switch macros anywhere in the workspace. Generic names (`USER` as a
/// fixture fallback) are not switch-specific: skip those without an underscore.
fn switch_names(sources: &[Source]) -> BTreeSet<String> {
    let macros = re(r#"(?:test_var|test_string|fixture_var)!\(\s*"([A-Z][A-Z0-9_]*)""#);

    sources
        .iter()
        .filter(|(_, text)| text.contains("_var!(") || text.contains("test_string!("))
        .flat_map(|(_, text)| {
            macros
                .captures_iter(text)
                .map(|c| c[1].to_string())
                .collect::<Vec<_>>()
        })
        .filter(|name| name.contains('_'))
        .collect()
}

/// Switch literals outside the macros and the gated modules.
fn source_problems(sources: &[Source], names: &BTreeSet<String>) -> Vec<String> {
    let literal = re(r#""([A-Z][A-Z0-9_]*)""#);
    let inside = re(r"(?:test_var|test_string|fixture_var)!\(\s*$");
    let mut issues = Vec::new();

    for (relative, text) in sources {
        if GATED.iter().any(|gated| relative.starts_with(gated)) {
            continue;
        }

        for (index, line) in text.lines().enumerate() {
            if !line.contains('"') || line.trim_start().starts_with("//") {
                continue;
            }

            for found in literal.captures_iter(line) {
                let (name, start) = (&found[1], found.get(0).map_or(0, |m| m.start()));

                if (names.contains(name) || is_always(name)) && !inside.is_match(&line[..start]) {
                    issues.push(format!(
                        concat!(
                            "{}:{}: switch {} outside stilra_sys::test_var!/test_string!/",
                            "fixture_var! (it would ship in release binaries)"
                        ),
                        relative,
                        index + 1,
                        name
                    ));
                }
            }
        }
    }

    issues
}

pub(super) fn shipped_crates() -> Result<BTreeSet<String>> {
    let text = std::fs::read_to_string(repo::root().join("nix/packages.nix"))
        .map_err(|e| format!("nix/packages.nix: {e}"))?;
    let group = re(r"crates = \[([^\]]*)\]");
    let quoted = re(r#""([^"]+)""#);

    Ok(group
        .captures_iter(&text)
        .flat_map(|g| {
            quoted
                .captures_iter(&g[1])
                .map(|c| c[1].to_string())
                .collect::<Vec<_>>()
        })
        .collect())
}

fn self_test(names: &BTreeSet<String>) -> bool {
    let planted = vec![(
        "planted.rs".to_string(),
        "fn f() { let _ = std::env::var_os(\"WM_TEST_PLANTED\"); }\n".to_string(),
    )];
    let clean = vec![(
        "clean.rs".to_string(),
        "fn f() { let _ = stilra_sys::test_var!(\"WM_TEST_PLANTED\"); }\n".to_string(),
    )];
    let planted_bin = vec![(
        "planted.bin".to_string(),
        b"\x7fELF\0\0WM_TEST_PLANTED\0STILRA_LOG\0".to_vec(),
    )];
    let clean_bin = vec![(
        "clean.bin".to_string(),
        b"\x7fELF\0\0STILRA_LOG\0STILRA_PROFILE\0".to_vec(),
    )];
    let checks = [
        (
            "planted source fails",
            !source_problems(&planted, names).is_empty(),
        ),
        (
            "macro source passes",
            source_problems(&clean, names).is_empty(),
        ),
        (
            "planted binary fails",
            !binary_problems(&planted_bin, names).is_empty(),
        ),
        (
            "clean binary passes",
            binary_problems(&clean_bin, names).is_empty(),
        ),
    ];

    for (label, passed) in &checks {
        println!("{}: {label}", if *passed { "ok" } else { "FAILED" });
    }

    checks.iter().all(|(_, passed)| *passed)
}

fn execute(args: &[String]) -> Result<bool> {
    let (all, shipped) = sources()?;
    let names = switch_names(&all);

    let issues = match args.first().map(String::as_str) {
        Some("--self-test") => return Ok(self_test(&names)),
        Some("--release") => {
            let binaries: Vec<(String, Vec<u8>)> = release_binaries(&shipped_crates()?)?
                .into_iter()
                .map(|path| {
                    (
                        path.display().to_string(),
                        std::fs::read(&path).unwrap_or_default(),
                    )
                })
                .collect();

            println!(
                "scanned {} release binaries for {} switch names",
                binaries.len(),
                names.len()
            );
            binary_problems(&binaries, &names)
        }
        Some("--binaries") => {
            let binaries: Vec<(String, Vec<u8>)> = args[1..]
                .iter()
                .map(|path| (path.clone(), std::fs::read(path).unwrap_or_default()))
                .collect();

            binary_problems(&binaries, &names)
        }
        _ => source_problems(&all[..shipped], &names),
    };

    for issue in &issues {
        println!("{issue}");
    }

    Ok(issues.is_empty())
}

pub fn run(args: &[String]) -> ExitCode {
    match execute(args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => finish(Err(message)),
    }
}

#[cfg(test)]
mod tests {
    use super::{is_always, source_problems, switch_names};
    use std::collections::BTreeSet;

    fn names() -> BTreeSet<String> {
        ["WM_TEST_PLANTED".to_string()].into()
    }

    #[test]
    fn multiline_macro_names_still_protect_other_files() {
        let sources = [
            ("harness.rs".into(), "fixture_var!(\n \"SOME_KEY\")".into()),
            ("ship.rs".into(), "unrelated();\nf(\"SOME_KEY\");".into()),
        ];
        let names = switch_names(&sources);
        assert!(names.contains("SOME_KEY"));
        assert!(source_problems(&sources[1..], &names)[0].starts_with("ship.rs:2:"));
    }

    #[test]
    fn always_patterns() {
        assert!(is_always("WM_TEST_X1"));
        assert!(is_always("STILRA_VCLOCK"));
        assert!(!is_always("WM_TEST_"));
        assert!(!is_always("STILRA_LOG"));
    }

    #[test]
    fn gated_modules_and_comments_are_skipped() {
        let text = "// \"WM_TEST_PLANTED\"\n".to_string();
        let gated = (
            "libs/platform/sys/runtime/src/vclock.rs".to_string(),
            "x(\"WM_TEST_PLANTED\")".to_string(),
        );

        assert!(source_problems(&[("a.rs".to_string(), text), gated], &names()).is_empty());
    }
}
