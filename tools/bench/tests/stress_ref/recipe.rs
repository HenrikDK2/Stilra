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

const PACKAGES: [&str; 10] = [
    "-p",
    "stilra-wm",
    "-p",
    "wm-bench",
    "-p",
    "stilra-files",
    "-p",
    "stilra-profile",
    "-p",
    "stilra-panel",
];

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
    executable(
        &root.join("tools/scripts/dev/run"),
        &fs::read_to_string(repository.join("tools/scripts/dev/run")).unwrap(),
    );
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
    let bins: &[&str] = if hidden {
        &["stilra-wm", "wm-bench", "stilra-profile"]
    } else {
        &[
            "stilra-wm",
            "stilra",
            "wm-bench",
            "stilra-profile",
            "stilra-panel",
        ]
    };
    let mut expected: Vec<&str> = [
        "cargo",
        "build",
        "--quiet",
        "--locked",
        "--profile",
        "release",
    ]
    .to_vec();
    expected.extend(PACKAGES);
    for binary in bins {
        expected.extend(["--bin", binary]);
    }
    assert_eq!(calls[0], expected, "{calls:?}");
    if failure != "release" {
        let tool = [
            "cargo",
            "build",
            "--quiet",
            "--locked",
            "-p",
            "stilra-bench",
        ];
        assert_eq!(calls[1], tool, "{calls:?}");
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
        assert_eq!(calls[2], sandbox, "{calls:?}");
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
        "tool" => 2,
        _ => 3,
    };
    let phases: Vec<_> = rows
        .iter()
        .map(|row| row.get("phase").as_str().unwrap())
        .collect();
    assert_eq!(calls, count, "{rows:?}");
    assert_eq!(
        phases,
        ["stress-release-build", "stress-tool-build", "bench-stress"][..count]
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
        let real_cp =
            String::from_utf8(Command::new("which").arg("cp").output().unwrap().stdout).unwrap();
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
