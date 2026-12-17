//! Stand-in profile collector for the bounded collector tests: `_worker` writes a partial capture
//! and behaves per `COLLECTOR_TEST_WORKER`; `stop` behaves per `COLLECTOR_TEST_STOP`. Files land in
//! `$HOME`, the test's scratch directory.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::thread::sleep;
use std::time::Duration;

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

fn write(home: &Path, name: &str, text: &str) {
    fs::write(home.join(name), text).unwrap();
}

fn wait_for(path: &Path) {
    while !path.exists() {
        sleep(Duration::from_millis(10));
    }
}

/// The pid of a child left running on purpose: the collector under test must stop it.
fn leave(child: Child) -> u32 {
    child.id()
}

/// A detached `sleep 30` that, like a perf helper, may hold the worker's stdout open.
fn helper(home: &Path) {
    let child = Command::new("sleep").arg("30").spawn().unwrap();
    write(home, "helper.pid", &format!("{}\n", leave(child)));
}

fn worker(home: &Path, args: &[String]) -> ExitCode {
    if var("TMPDIR") != home.to_string_lossy() {
        return ExitCode::FAILURE;
    }
    write(home, "diagnostics", &var("STILRA_PROFILE_DIAGNOSTICS"));
    write(home, "worker.pid", &format!("{}\n", std::process::id()));
    write(home, "arguments", &format!("{}\n", args.join(" ")));
    let profile = PathBuf::from(var("XDG_STATE_HOME")).join("stilra/profiles/fixture");
    fs::create_dir_all(&profile).unwrap();
    write(&profile, "samples.jsonl", "partial\n");
    match var("COLLECTOR_TEST_WORKER").as_str() {
        "ready" => {
            println!("{}", profile.display());
            wait_for(&home.join("stopped"));
        }
        "timeout" => {
            let child = Command::new(var("TEST_BINARY"))
                .args(["--exact", "collector::tests::helper_fixture", "--nocapture"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            write(home, "helper.pid", &format!("{}\n", leave(child)));
            wait_for(&home.join("detached.pid"));
            sleep(Duration::from_secs(30));
        }
        "eof0" => helper(home),
        "eof7" => {
            helper(home);
            return ExitCode::from(7);
        }
        "invalid" => {
            println!("/tmp");
            sleep(Duration::from_secs(30));
        }
        _ => return ExitCode::from(9),
    }
    ExitCode::SUCCESS
}

fn stop(home: &Path) -> ExitCode {
    write(home, "stop-diagnostics", &var("STILRA_PROFILE_DIAGNOSTICS"));
    write(home, "stop.pid", &format!("{}\n", std::process::id()));
    match var("COLLECTOR_TEST_STOP").as_str() {
        "ready" => write(home, "stopped", ""),
        "timeout" => sleep(Duration::from_secs(30)),
        "failure" => return ExitCode::from(7),
        _ => return ExitCode::from(9),
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let home = PathBuf::from(var("HOME"));
    match args.first().map(String::as_str) {
        Some("_worker") => worker(&home, &args),
        Some("stop") => stop(&home),
        _ => ExitCode::from(9),
    }
}
