//! Run the actual Just recipe with command fixtures to verify phase boundaries and flags,
//! and the VM evidence-export command taken from `nix/tests/stress.nix`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use stilra_tool_common::json::Json;
use stilra_tool_common::testing::TempDir;

/// Records argv in `calls.jsonl`; `cargo` exits 23 in the phase named by `RECIPE_FAIL`.
const COMMAND: &str = r#"#!/bin/bash
name=${0##*/}
phase=tool
printf '["%s"' "$name" >> calls.jsonl
for arg in "$@"; do
    printf ',"%s"' "$arg" >> calls.jsonl
    [ "$arg" = --profile ] && phase=release
done
printf ']\n' >> calls.jsonl
if [ "$name" = cargo ] && [ "${RECIPE_FAIL:-}" = "$phase" ]; then exit 23; fi
exit 0
"#;

/// Counts invocations in `copies`; the `EXPORT_FAIL`th one exits 23, others run the real cp.
const COPY: &str = r#"#!/bin/bash
count=1
[ -f copies ] && count=$(( $(cat copies) + 1 ))
printf %s "$count" > copies
if [ "${EXPORT_FAIL:-}" = "$count" ]; then exit 23; fi
exec "$REAL_CP" "$@"
"#;

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn executable(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

fn path_with(bin: &Path) -> String {
    format!("{}:{}", bin.display(), std::env::var("PATH").unwrap())
}

fn strings(row: &Json) -> Vec<&str> {
    row.items()
        .iter()
        .map(|item| item.as_str().unwrap())
        .collect()
}

fn run_recipe(root: &TempDir, args: &[&str], failure: &str) -> std::process::Output {
    let repository = repository();
    executable(&root.join("bin/cargo"), COMMAND);
    executable(&root.join("tools/scripts/dev/sandbox"), COMMAND);
    // The run wrapper compiles its sources from lib/ on first use.
    for name in ["run", "lib/run.rs", "lib/run_digest.rs"] {
        executable(
            &root.join("tools/scripts/dev").join(name),
            &fs::read_to_string(repository.join("tools/scripts/dev").join(name)).unwrap(),
        );
    }
    Command::new("just")
        .arg("--justfile")
        .arg(repository.join(".justfile"))
        .arg("--working-directory")
        .arg(root.path())
        .arg("bench-stress")
        .args(args)
        .env("PATH", path_with(&root.join("bin")))
        .env("CARGO_TARGET_DIR", ".target")
        .env("STILRA_BENCH_PROFILE", "release")
        .env("RECIPE_FAIL", failure)
        .output()
        .unwrap()
}

fn check(hidden: bool, failure: &str) {
    let root = TempDir::new("recipe proof");
    let mut args: Vec<&str> = if hidden {
        vec!["--hidden-workspace"]
    } else {
        vec!["--windows", "1", "--files", "0", "--rounds", "0"]
    };
    args.extend(["--out", ".target/stress/proof"]);
    let result = run_recipe(&root, &args, failure);
    let calls = check_calls(&root, &args, &result, hidden, failure);
    check_metrics(&root, calls, failure);
}

/// The release build of `packages`. Package feature unification needs every --bin in every
/// package, so the recipe builds --bins.
fn build<'a>(packages: &[&'a str]) -> Vec<&'a str> {
    let mut call = vec![
        "cargo",
        "build",
        "--quiet",
        "--locked",
        "--profile",
        "release",
    ];
    call.extend(packages.iter().flat_map(|package| ["-p", package]));
    call.push("--bins");
    call
}

fn check_calls(
    root: &TempDir,
    args: &[&str],
    result: &std::process::Output,
    hidden: bool,
    failure: &str,
) -> usize {
    let text = fs::read_to_string(root.join("calls.jsonl")).unwrap();
    let calls: Vec<Vec<String>> = text
        .lines()
        .map(|line| {
            strings(&Json::parse(line).unwrap())
                .into_iter()
                .map(String::from)
                .collect()
        })
        .collect();
    let mut shipped = vec!["stilra-wm", "stilra-profile"];
    if !hidden {
        shipped.push("stilra-panel");
    }
    assert_eq!(calls[0], build(&shipped), "{calls:?}");
    if failure != "release" {
        let tool = [
            "cargo",
            "build",
            "--quiet",
            "--locked",
            "-p",
            "stilra-bench",
        ];
        assert_eq!(calls[1], build(&["wm-bench"]), "{calls:?}");
        assert_eq!(calls[2], tool, "{calls:?}");
    }
    if failure.is_empty() {
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let mut sandbox = vec![
            "sandbox",
            "--bench",
            ".target/debug/stilra-bench",
            "bench-stress",
            ".target/release",
        ];
        sandbox.extend(args);
        assert_eq!(calls[3], sandbox, "{calls:?}");
    } else {
        assert!(!result.status.success(), "{result:?}");
    }
    calls.len()
}

fn check_metrics(root: &TempDir, calls: usize, failure: &str) {
    let metrics = fs::read_to_string(root.join(".target/logs/command-metrics.jsonl")).unwrap();
    let rows: Vec<Json> = metrics
        .lines()
        .map(|line| Json::parse(line).unwrap())
        .collect();
    let count = match failure {
        "release" => 1,
        "tool" => 3,
        _ => 4,
    };
    let phases: Vec<_> = rows
        .iter()
        .map(|row| row.get("phase").as_str().unwrap())
        .collect();
    assert_eq!(calls, count, "{rows:?}");
    assert_eq!(
        phases,
        [
            "stress-release-build",
            "stress-harness-build",
            "stress-tool-build",
            "bench-stress"
        ][..count]
    );
    let mut codes = vec![0.0; count - 1];
    codes.push(if failure.is_empty() { 0.0 } else { 23.0 });
    let found: Vec<_> = rows
        .iter()
        .map(|row| row.get("exit_code").as_f64().unwrap())
        .collect();
    assert_eq!(found, codes, "{rows:?}");
}

#[test]
fn recipe_phase_wrappers_preserve_release_arguments_and_failures() {
    check(false, "");
    check(true, "");
    check(false, "release");
    check(false, "tool");
}

/// Packages whose own dependencies turn test hooks on, so that they never ship.
fn harness_packages() -> Vec<String> {
    let root = repository();
    let below = |path: &Path| -> Vec<PathBuf> {
        let entries = fs::read_dir(path).into_iter().flatten().flatten();
        entries.map(|entry| entry.path()).collect()
    };
    let manifests = ["packages", "libs"]
        .iter()
        .flat_map(|top| below(&root.join(top)))
        .flat_map(|group| below(&group))
        .filter_map(|member| fs::read_to_string(member.join("Cargo.toml")).ok());
    let mut found: Vec<String> = manifests
        .filter(|manifest| {
            let mut normal = false;
            manifest.lines().any(|line| {
                if line.starts_with('[') {
                    normal = line == "[dependencies]";
                }
                normal && (line.contains("\"test-switches\"") || line.contains("[\"testing\""))
            })
        })
        .map(|manifest| {
            let name = manifest
                .lines()
                .find_map(|line| line.strip_prefix("name = "));
            name.unwrap().trim_matches('"').to_owned()
        })
        .collect();
    found.sort_unstable();
    found
}

/// In one Cargo call with package feature unification, a harness package beside a shipped one
/// links shared crates against two builds of stilra-sys: the build fails, or ships test hooks.
#[test]
fn shipped_builds_never_select_a_harness_package() {
    let harness = harness_packages();
    assert!(
        harness.iter().any(|name| name == "wm-journey"),
        "{harness:?}"
    );
    let recipes = fs::read_to_string(repository().join(".justfile")).unwrap();
    let build = recipes.split_once("\nbuild:\n").unwrap().1;
    let build: Vec<&str> = build.lines().next().unwrap().split(' ').collect();
    let stress = recipes.split_once("local packages=(").unwrap().1;
    let stress = stress.split_once("local build=(").unwrap().0;
    let shipped = stress.lines().filter(|line| !line.contains("harness+=("));
    let shipped: Vec<&str> = shipped
        .flat_map(|line| {
            line.split("harness=(")
                .next()
                .unwrap()
                .split([' ', '(', ')'])
        })
        .collect();
    assert!(shipped.contains(&"stilra-wm"), "{shipped:?}");

    for name in &harness {
        let excluded = build.windows(2).any(|pair| pair == ["--exclude", name]);
        assert!(excluded, "`just build` must exclude {name}");
        assert!(
            !shipped.contains(&name.as_str()),
            "bench-stress ships {name}"
        );
    }
}

/// The single `machine.execute("..." "...")` command of the VM test script.
fn export_command() -> String {
    let nix = fs::read_to_string(repository().join("nix/tests/stress.nix")).unwrap();
    let script = nix.split_once("testScript = ''").unwrap().1;
    assert_eq!(script.matches(".execute(").count(), 1);
    let call = script.split_once(".execute(").unwrap().1;
    let call = &call[..call.find(')').unwrap()];
    let mut command = String::new();
    let mut parts = call.split('"');
    parts.next();
    while let Some(literal) = parts.next() {
        assert!(!literal.contains('\\'), "escapes unsupported: {literal}");
        command += literal;
        parts.next();
    }
    command
}

fn quote(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', "'\\''"))
}

#[test]
fn evidence_export_copies_logs_and_reports_each_copy_failure() {
    let command = export_command();
    for failure in ["", "1", "2"] {
        let root = TempDir::new("export proof");
        for directory in ["input/stress", "input/logs", "shared"] {
            fs::create_dir_all(root.join(directory)).unwrap();
        }
        fs::write(root.join("input/stress/manifest.json"), "{}").unwrap();
        fs::write(root.join("input/logs/build.log"), "diagnostics").unwrap();
        executable(&root.join("bin/cp"), COPY);
        let command = command
            .replace(
                "/home/stress/repository/.target",
                &quote(&root.join("input")),
            )
            .replace("/tmp/shared", &quote(&root.join("shared")));
        let found = Command::new("sh").args(["-c", "command -v cp"]).output();
        let real_cp = String::from_utf8(found.unwrap().stdout).unwrap();
        let result = Command::new("bash")
            .args(["-c", &command])
            .current_dir(root.path())
            .env("PATH", path_with(&root.join("bin")))
            .env("EXPORT_FAIL", failure)
            .env("REAL_CP", real_cp.trim())
            .output()
            .unwrap();
        let code = if failure.is_empty() { 0 } else { 23 };
        assert_eq!(result.status.code(), Some(code), "{result:?}");
        let copies = fs::read_to_string(root.join("copies")).unwrap();
        assert_eq!(copies, if failure == "1" { "1" } else { "2" });
        if failure.is_empty() {
            assert!(root.join("shared/stress/manifest.json").is_file());
            let log = fs::read_to_string(root.join("shared/stress/runner-logs/build.log"));
            assert_eq!(log.unwrap(), "diagnostics");
        }
    }
}
