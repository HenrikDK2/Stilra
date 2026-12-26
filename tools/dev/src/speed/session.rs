//! `--session`: the owner's tool cost model, per tool and in total.
//!
//! session cost = cold compile × P(built in a session) + calls per session × call latency.

use super::calls::{self, TOOLS};
use super::rows::{Row, median, time_ok, time_usage};
use super::tools;
use crate::common::{persist::Scratch, repo};
use std::path::{Path, PathBuf};
use std::process::Command;

const SAMPLES: usize = 10;
/// Which crate each tool compiles in, and the source paths whose change rebuilds it.
const DEV_CRATE: (&str, &[&str]) = ("stilra-dev", &["tools/dev", "tools/common", "Cargo.lock"]);
const LAUNCHER_CRATE: (&str, &[&str]) = (
    "stilra-launcher",
    &["tools/launcher", "tools/scripts/dev/lib/launcher"],
);

/// Median seconds of `SAMPLES` runs after one warm-up run.
fn latency(mut run: impl FnMut() -> Result<f64, String>) -> Result<f64, String> {
    run()?;
    let mut samples = (0..SAMPLES)
        .map(|_| run())
        .collect::<Result<Vec<f64>, String>>()?;

    Ok(median(&mut samples))
}

fn script(root: &Path, name: &str, args: &[&str]) -> Command {
    let mut command = Command::new(root.join("tools/scripts/dev").join(name));
    command.args(args).current_dir(root);

    command
}

fn run_wrapper(root: &Path) -> Result<f64, String> {
    time_ok(&mut script(root, "run", &["speed-session", "--", "true"]))
}

/// Per-call latency of each tool, in `TOOLS` order.
fn latencies() -> [Result<f64, String>; 4] {
    let root = repo::root();

    [
        latency(|| run_wrapper(root)),
        latency(|| time_ok(&mut script(root, "dev", &["true"]))),
        latency(|| time_ok(&mut tools::dev(&["just", "lint"]))),
        latency(|| time_usage(&mut script(root, "stilra-dev", &["--help"]))),
    ]
}

/// Cold build of the developer tool with private Cargo output.
fn cold_dev(root: &Path) -> Result<f64, String> {
    let scratch = Scratch::new(&std::env::temp_dir(), "stilra-speed-build")
        .map_err(|error| format!("speed build directory: {error}"))?;
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut command = script(
        root,
        "dev",
        &["cargo", "build", "--locked", "--quiet", "-p", "stilra-dev"],
    );
    command
        .env("STILRA_DEV_BIN", executable)
        .env("CARGO_TARGET_DIR", scratch.path())
        .env("CARGO_BUILD_BUILD_DIR", scratch.path());
    time_ok(&mut command)
}

/// Cold build of the launcher: the plain rustc line of tools/scripts/dev/lib/launcher.
fn cold_launcher() -> Result<f64, String> {
    let scratch = Scratch::new(&std::env::temp_dir(), "stilra-speed-launcher")
        .map_err(|error| format!("speed launcher directory: {error}"))?;
    let out = scratch.path().join("stilra-launcher");
    let mut command = Command::new("rustc");
    command
        .args([
            "--edition",
            "2024",
            "-O",
            "--cap-lints",
            "allow",
            "--crate-name",
            "stilra_launcher",
        ])
        .args(["--crate-type", "bin", "-o"])
        .arg(&out)
        .arg(repo::root().join("tools/launcher/src/main.rs"));
    time_ok(&mut command)
}

fn transcripts() -> PathBuf {
    std::env::var_os("HOME").map_or_else(PathBuf::new, |home| {
        PathBuf::from(home).join(".claude/projects")
    })
}

/// One row per tool plus a total; seconds are the session cost.
pub fn measure() -> Vec<Row> {
    let (calls, sessions) = calls::average(&transcripts());
    let source = if sessions == 0 {
        "default calls".to_string()
    } else {
        format!("calls avg of {sessions} transcripts")
    };

    let chances = [DEV_CRATE, LAUNCHER_CRATE].map(|(_, paths)| calls::built_probability(paths));
    session_rows(
        calls,
        &source,
        latencies(),
        [cold_dev(repo::root()), cold_launcher()],
        chances,
    )
}

fn session_rows(
    calls: [f64; 4],
    source: &str,
    latencies: [Result<f64, String>; 4],
    compiles: [Result<f64, String>; 2],
    chances: [f64; 2],
) -> Vec<Row> {
    let groups = [DEV_CRATE, LAUNCHER_CRATE];
    let mut rows = Vec::new();
    let mut total = 0.0;
    let mut counted = [false; 2];

    for (i, (tool, latency)) in TOOLS.iter().zip(&latencies).enumerate() {
        let metric = format!("session {tool}");
        // The run wrapper has its own rustc build outside both Cargo groups.
        if *tool == "run" {
            match latency {
                Ok(seconds) => {
                    let cost = calls[i] * seconds;
                    let note = format!(
                        "{:.0} calls x {seconds:.3}s (latency only); {source}",
                        calls[i]
                    );
                    total += cost;
                    rows.push(Row::new(metric, cost, note));
                }
                Err(error) => rows.push(Row::failed(metric, error.clone())),
            }

            continue;
        }

        let group = usize::from(*tool == "launcher");
        let (name, _) = groups[group];

        match (latency, &compiles[group]) {
            (Ok(latency), Ok(compile)) => {
                let cost = compile * chances[group] + calls[i] * latency;
                let note = format!(
                    "{:.0} calls x {latency:.3}s + {name} cold {compile:.1}s x P {:.1}; {source}",
                    calls[i], chances[group]
                );

                total += calls[i] * latency
                    + if counted[group] {
                        0.0
                    } else {
                        compile * chances[group]
                    };
                counted[group] = true;
                rows.push(Row::new(metric, cost, note));
            }
            (Err(error), _) | (_, Err(error)) => rows.push(Row::failed(metric, error.clone())),
        }
    }

    rows.push(Row::new(
        "session total",
        total,
        "compile of a shared crate counted once",
    ));

    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::testing::TempDir;
    use std::os::unix::fs::PermissionsExt;

    fn executable(root: &TempDir, name: &str, body: &str) {
        let path = root.write(name, format!("#!/bin/sh\nset -eu\n{body}\n"));
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn session_timings_run_current_commands_and_leave_shared_outputs_alone() {
        let root = TempDir::new("speed-session");
        let sentinel = root.write(".target/retained", "shared output");
        executable(
            &root,
            "tools/scripts/dev/run",
            "test \"$*\" = 'speed-session -- true'\nprintf 'run\\n' >> invocations\nexec \"$3\"",
        );
        executable(
            &root,
            "tools/scripts/dev/dev",
            "test \"$*\" = 'cargo build --locked --quiet -p stilra-dev'\ntest -d \"$CARGO_TARGET_DIR\"\ntest \"$CARGO_TARGET_DIR\" = \"$CARGO_BUILD_BUILD_DIR\"\ntest \"$CARGO_TARGET_DIR\" != \"$PWD/.target\"\nprintf '%s' \"$CARGO_TARGET_DIR\" > target-path\nprintf 'build\\n' >> invocations",
        );

        run_wrapper(root.path()).unwrap();
        cold_dev(root.path()).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("invocations")).unwrap(),
            "run\nbuild\n"
        );
        let target_path = std::fs::read_to_string(root.join("target-path")).unwrap();
        assert!(!Path::new(&target_path).exists());
        assert_eq!(std::fs::read_to_string(sentinel).unwrap(), "shared output");
    }

    #[test]
    fn standalone_run_only_pays_for_calls_even_if_the_dev_build_fails() {
        let rows = session_rows(
            [3.0, 1.0, 2.0, 1.0],
            "fixture",
            [Ok(0.5), Ok(1.0), Ok(2.0), Ok(0.25)],
            [Err("build failed".into()), Ok(4.0)],
            [1.0, 0.5],
        );
        assert_eq!(rows[0].metric, "session run");
        assert_eq!(rows[0].seconds, 1.5);
        assert!(rows[0].note.contains("latency only"));
        assert_eq!(rows[1].seconds, -1.0);
        assert_eq!(rows[3].seconds, 2.25);
        assert_eq!(rows[4].seconds, 3.75);
    }
}
