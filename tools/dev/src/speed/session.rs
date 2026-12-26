//! `--session`: the owner's tool cost model, per tool and in total.
//!
//! session cost = cold compile × P(built in a session) + calls per session × call latency.

use super::calls::{self, TOOLS};
use super::rows::{Row, median, time_ok, time_usage};
use super::tools;
use crate::common::repo;
use std::path::PathBuf;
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

fn script(name: &str, args: &[&str]) -> Command {
    let mut command = Command::new(repo::root().join("tools/scripts/dev").join(name));
    command.args(args).current_dir(repo::root());

    command
}

/// Per-call latency of each tool, in `TOOLS` order.
fn latencies() -> [Result<f64, String>; 4] {
    [
        latency(|| time_ok(&mut script("run", &["speed-session", "--", "true"]))),
        latency(|| time_ok(&mut script("dev", &["true"]))),
        latency(|| time_ok(&mut tools::dev(&["just", "lint"]))),
        latency(|| time_usage(&mut script("stilra-dev", &["--help"]))),
    ]
}

/// Cold build of a tool crate: `cargo clean -p`, then `cargo build -p`, through a copy of the
/// running binary so the dev wrapper does not rebuild it behind the timer.
fn cold_dev() -> Result<f64, String> {
    cold_crate("stilra-dev")
}

fn cold_crate(package: &str) -> Result<f64, String> {
    let copy = repo::root().join(".target/speed/stilra-dev-run");
    let io = |e: std::io::Error| format!("{}: {e}", copy.display());

    std::fs::create_dir_all(copy.parent().unwrap_or(repo::root())).map_err(io)?;
    std::fs::copy(std::env::current_exe().map_err(io)?, &copy).map_err(io)?;
    let run = |args: &[&str]| {
        let mut command = tools::dev(args);
        command.env("STILRA_DEV_BIN", &copy);

        time_ok(&mut command)
    };

    run(&["cargo", "clean", "-p", package])?;

    run(&["cargo", "build", "--locked", "--quiet", "-p", package])
}

/// Cold build of the launcher: the plain rustc line of tools/scripts/dev/lib/launcher.
fn cold_launcher() -> Result<f64, String> {
    let out = repo::root().join(".target/speed/stilra-launcher-cold");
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
    let seconds = time_ok(&mut command);
    let _ = std::fs::remove_file(out);

    seconds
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
        [cold_dev(), cold_launcher()],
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
