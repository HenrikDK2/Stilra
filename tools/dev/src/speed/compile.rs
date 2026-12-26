//! Incremental compile timings: a one-line source edit per crate, then the commit-identity rebuild.

use super::guard::{TouchGuard, append_comment};
use super::rows::{Row, time_ok};
use super::tools::dev;
use std::path::{Path, PathBuf};
use std::process::Command;

/// (package, a source file whose edit invalidates the crate)
const CRATES: &[(&str, &str)] = &[
    ("stilra-sys", "libs/platform/sys/src/lib.rs"),
    ("stilra-ui", "libs/toolkit/ui/src/lib.rs"),
    ("stilra-wm", "packages/stilra-wm/main/src/lib.rs"),
];

fn isolated(mut command: Command, root: &Path) -> Command {
    command
        .current_dir(root)
        .env("CARGO_TARGET_DIR", root.join(".target"))
        .env("CARGO_BUILD_BUILD_DIR", root.join(".target"));
    command
}

fn check(package: &str, root: &Path) -> Command {
    isolated(
        dev(&["cargo", "check", "--locked", "--quiet", "-p", package]),
        root,
    )
}

/// The flow profile enables `stilra-sys/test-switches`, which cargo accepts only when a selected
/// package depends on stilra-sys: crates that do not (stilra-ui) are built together with it.
fn flow_build(package: &str, root: &Path) -> Command {
    let mut args = vec![
        "cargo",
        "flow-test",
        "--locked",
        "--quiet",
        "--no-run",
        "-p",
        package,
    ];

    if package == "stilra-ui" {
        args.extend(["-p", "stilra-sys"]);
    }

    isolated(dev(&args), root)
}

fn timed(metric: String, note: &str, command: &mut Command) -> Row {
    match time_ok(command) {
        Ok(seconds) => Row::new(metric, seconds, note),
        Err(error) => Row::failed(metric, error),
    }
}

/// Edit one source file of the crate, then time `cargo check` and the flow-test build.
fn crate_rows(package: &str, file: &str, root: &Path) -> Vec<Row> {
    let (check_name, flow_name) = (
        format!("incremental check {package}"),
        format!("incremental flow-test build {package}"),
    );

    for mut warm in [check(package, root), flow_build(package, root)] {
        if let Err(error) = time_ok(&mut warm) {
            let note = format!("warm-up: {error}");

            return vec![Row::failed(check_name, &note), Row::failed(flow_name, note)];
        }
    }

    if let Err(error) = append_comment(root, file) {
        return vec![
            Row::failed(check_name, &error),
            Row::failed(flow_name, error),
        ];
    }

    vec![
        timed(
            check_name,
            "one comment appended",
            &mut check(package, root),
        ),
        timed(
            flow_name,
            "one comment appended",
            &mut flow_build(package, root),
        ),
    ]
}

/// Incremental `cargo check` and flow-test build per crate.
pub fn incremental(root: &Path) -> Vec<Row> {
    CRATES
        .iter()
        .flat_map(|(package, file)| crate_rows(package, file, root))
        .collect()
}

fn git_path(name: &str, root: &Path) -> Option<PathBuf> {
    let output = Command::new("git")
        .current_dir(root)
        .args(["rev-parse", "--path-format=absolute", "--git-path", name])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();

    (output.status.success() && !text.is_empty()).then(|| PathBuf::from(text))
}

/// The files `libs/support/log/build.rs` watches: HEAD, packed-refs and the branch ref.
fn watched(root: &Path) -> Vec<PathBuf> {
    let branch = Command::new("git")
        .current_dir(root)
        .args(["symbolic-ref", "-q", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());

    ["HEAD", "packed-refs"]
        .into_iter()
        .map(str::to_string)
        .chain(branch)
        .filter_map(|name| git_path(&name, root))
        .filter(|path| path.exists())
        .collect()
}

/// The rebuild a commit causes: the watched git files are touched without changing the branch,
/// which reruns the log crate's build script and rebuilds everything above it.
pub fn after_commit(root: &Path) -> Row {
    let metric = "rebuild after commit stilra-wm";
    let mut warm = flow_build("stilra-wm", root);

    if let Err(error) = time_ok(&mut warm) {
        return Row::failed(metric, format!("warm-up: {error}"));
    }

    let _touch = match TouchGuard::touch(&watched(root)) {
        Ok(guard) => guard,
        Err(error) => return Row::failed(metric, error),
    };

    timed(
        metric.to_string(),
        "git HEAD inputs touched",
        &mut flow_build("stilra-wm", root),
    )
}
