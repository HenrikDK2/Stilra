//! Run the actual Just recipe with command fixtures to verify phase boundaries and flags,
//! and the VM evidence-export command taken from `nix/tests/stress.nix`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use stilra_tool_common::json::Json;
use stilra_tool_common::testing::TempDir;

/// Records argv in `calls.jsonl`, except the workspace query that the real Cargo answers; `cargo` exits 23 in the phase named by `RECIPE_FAIL`.
const COMMAND: &str = r#"#!/bin/sh
name=${0##*/}
if [ "$name $1" = "cargo metadata" ]; then exec "$REAL_CARGO" "$@"; fi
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
const COPY: &str = r#"#!/bin/sh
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

/// `just ARGS` from this repository's recipes, in `root` with the command fixtures.
fn just(root: &TempDir, args: &[&str], failure: &str) -> std::process::Output {
    let repository = repository();
    executable(&root.join("bin/cargo"), COMMAND);
    executable(&root.join("tools/scripts/dev/sandbox"), COMMAND);
    // The real run wrapper: a copy would compile its sources again for every test.
    executable(
        &root.join("tools/scripts/dev/run"),
        &format!(
            "#!/bin/sh\nexec {} \"$@\"\n",
            quote(&repository.join("tools/scripts/dev/run"))
        ),
    );
    Command::new("just")
        .arg("--justfile")
        .arg(repository.join(".justfile"))
        .arg("--working-directory")
        .arg(root.path())
        .args(args)
        .env("PATH", path_with(&root.join("bin")))
        .env("CARGO_TARGET_DIR", ".target")
        .env("STILRA_BENCH_PROFILE", "release")
        .env("RECIPE_FAIL", failure)
        .env("REAL_CARGO", env!("CARGO"))
        // Where the wrapper keeps its binary: a sandbox starts with an empty cache of its own.
        .env("XDG_CACHE_HOME", env!("CARGO_TARGET_TMPDIR"))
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
    let result = just(&root, &[&["bench-stress"], &args[..]].concat(), failure);
    let phases = check_calls(&root, &args, &result, hidden, failure);
    check_metrics(&root, phases, failure);
}

/// The stress build of one package. Selecting several in one call links shared crates against two
/// builds of a dependency; package feature unification also needs --bins rather than --bin. The
/// workload measures through test switches, which no shipped package turns on by itself.
fn build(package: &str) -> Vec<&str> {
    let flags =
        "cargo build --quiet --locked --profile release --features stilra-sys/test-switches";
    let mut call: Vec<&str> = flags.split(' ').collect();
    call.extend(["-p", package, "--bins"]);
    call
}

/// Every recorded command, in order.
fn calls(root: &TempDir) -> Vec<Vec<String>> {
    let text = fs::read_to_string(root.join("calls.jsonl")).unwrap();
    let words = |line| {
        strings(&Json::parse(line).unwrap())
            .into_iter()
            .map(String::from)
            .collect()
    };
    text.lines().map(words).collect()
}

fn check_calls(
    root: &TempDir,
    args: &[&str],
    result: &std::process::Output,
    hidden: bool,
    failure: &str,
) -> usize {
    let calls = calls(root);
    let mut packages = vec!["stilra-wm", "stilra-profile", "wm-bench"];
    if !hidden {
        packages.push("stilra-panel");
    }
    if failure == "release" {
        packages.truncate(1);
    }
    let count = packages.len();
    for (call, package) in calls.iter().zip(packages) {
        assert_eq!(*call, build(package), "{calls:?}");
    }
    if failure != "release" {
        let tool = [
            "cargo",
            "build",
            "--quiet",
            "--locked",
            "-p",
            "stilra-bench",
        ];
        assert_eq!(calls[count], tool, "{calls:?}");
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
        assert_eq!(calls[count + 1], sandbox, "{calls:?}");
    } else {
        assert!(!result.status.success(), "{result:?}");
    }
    // Phases: every package build is one.
    calls.len() - count + 1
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
fn recipe_phase_wrappers_preserve_release_arguments() {
    check(false, "");
}

#[test]
fn recipe_phase_wrappers_preserve_the_other_argument_form() {
    check(true, "");
}

#[test]
fn a_failed_release_phase_fails_the_recipe() {
    check(false, "release");
}

#[test]
fn a_failed_tool_phase_fails_the_recipe() {
    check(false, "tool");
}

/// `just build` over the real workspace: one Cargo call per package with a binary, none for a
/// package whose features turn test hooks on.
#[test]
fn release_build_selects_each_shipped_package_alone() {
    let root = TempDir::new("release build");
    let result = just(&root, &["build"], "");
    assert!(result.status.success(), "{result:?}");
    let calls = calls(&root);
    let mut packages = Vec::new();

    let tools = ["stilra-bench", "stilra-dev", "stilra-launch"];
    for call in calls.iter().filter(|call| call[1] == "build") {
        let package = call[6].as_str();
        let mut expected = vec![
            "cargo",
            "build",
            "--quiet",
            "--locked",
            "--release",
            "-p",
            package,
        ];
        if tools.contains(&package) {
            // These packages also declare fixture binaries that must never ship.
            expected.extend(["--bin", package]);
        } else {
            expected.push("--bins");
        }

        assert_eq!(call, &expected);
        packages.push(package);
    }

    let unique: std::collections::HashSet<_> = packages.iter().copied().collect();
    assert_eq!(unique.len(), packages.len(), "duplicate release build");
    for shipped in ["stilra-wm", "stilra-files", "stilra-panel", "wm-session"]
        .into_iter()
        .chain(tools)
    {
        assert!(unique.contains(shipped), "{shipped}: {packages:?}");
    }
    for harness in [
        "wm-bench",
        "wm-journey",
        "stilra-fakes",
        "stilra-journey-boot",
    ] {
        assert!(!unique.contains(harness), "{harness} must not ship");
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
