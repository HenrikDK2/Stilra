//! `--session`: the owner's tool cost model, per tool and in total.
//!
//! session cost = cold compile × P(built in a session) + calls per session × call latency.

use super::calls::{self, TOOLS};
use super::rows::{Row, median, time_command, time_ok};
use super::{hooks, tools};
use crate::common::repo;
use std::path::PathBuf;
use std::process::Command;

const SAMPLES: usize = 10;
/// Which crate each tool compiles in, and the source paths whose change rebuilds it.
const HOT_CRATE: (&str, &[&str]) = ("stilra-hot", &["tools/hot", "tools/common"]);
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
fn latencies() -> [Result<f64, String>; 6] {
    let hook = std::fs::read_to_string(".claude/settings.json")
        .ok()
        .and_then(|s| {
            hooks::commands(&s)
                .into_iter()
                .find(|c| c.contains("hook-pre"))
        });

    [
        match hook {
            Some(command) => latency(|| hooks::run_once(&command)),
            None => Err("no hook-pre command in .claude/settings.json".into()),
        },
        latency(|| {
            time_ok(&mut script(
                "ctx",
                &["outline", "tools/dev/src/speed/rows.rs"],
            ))
        }),
        latency(|| time_ok(&mut script("q", &["true"]))),
        latency(|| time_ok(&mut script("dev", &["true"]))),
        latency(|| time_ok(&mut tools::dev(&["just", "lint"]))),
        latency(|| time_command(&mut script("stilra-dev", &["--help"]), None)),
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
    let latencies = latencies();
    let groups = [HOT_CRATE, DEV_CRATE, LAUNCHER_CRATE];
    let compiles = [cold_crate("stilra-hot"), cold_dev(), cold_launcher()];
    let chances = groups.map(|(_, paths)| calls::built_probability(paths));
    let mut rows = Vec::new();
    let mut total = 0.0;
    let mut counted = [false; 3];

    for (i, (tool, latency)) in TOOLS.iter().zip(&latencies).enumerate() {
        let group = match *tool {
            "hook" | "ctx" | "q" => 0,
            "launcher" => 2,
            _ => 1,
        };
        let (name, _) = groups[group];
        let metric = format!("session {tool}");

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
