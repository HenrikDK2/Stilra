//! `journey-boot` runs tier-2 cases on the host (inside `tools/scripts/dev/dev`):
//!
//! - `journey-boot pilot [--runs N]`: the pilot, N fresh sandboxes, timings per phase.
//! - `journey-boot lock-idle [--runs N]`: idle lock and unlock, N fresh sandboxes.
//! - `journey-boot greeter-login [--runs N]`: greeter login into a session, N fresh sandboxes.
//! - `journey-boot flags`: the sandbox flags with their reasons (security review).
//! - `journey-boot symbols BINARY`: occurrences of the control protocol in a binary (0 expected
//!   for a build without the `testing` feature).
//! - `journey-boot agent SOCKET LOGS`: the in-sandbox agent (started by the harness).
//!
//! Build: `cargo flow-build -p stilra-journey-boot -p stilra-wm -p stilra-files --features stilra-wm/testing --bins`.

use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;
use stilra_journey_boot::{
    agent, appsmisc, flags, gate, greeter_login, host::Host, lock_idle, pilot, proflogs,
};

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn pilot(runs: usize) -> std::io::Result<bool> {
    let repo = std::env::current_dir()?;
    let host = Host::from_env(&repo)?;
    let mut done = Vec::new();
    let mut failures = 0;

    for index in 0..runs {
        match pilot::run(&host, index) {
            Ok(run) => {
                println!(
                    concat!(
                        "run {:2} ok total {:6.0} ms | sandbox {:4.0} buses {:4.0} boot {:5.0} ",
                        "app {:5.0} crash {:4.0} reboot {:5.0} reapp {:5.0} teardown {:4.0} | ",
                        "leftovers {}"
                    ),
                    index,
                    ms(run.total),
                    ms(run.sandbox),
                    ms(run.buses),
                    ms(run.boot),
                    ms(run.app),
                    ms(run.crash),
                    ms(run.reboot),
                    ms(run.reapp),
                    ms(run.teardown),
                    run.leftovers,
                );
                done.push(run);
            }
            Err(error) => {
                failures += 1;
                println!("run {index:2} FAILED: {error}");
            }
        }
    }

    if !done.is_empty() {
        let mean = |field: fn(&pilot::Run) -> Duration| {
            ms(done.iter().map(field).sum::<Duration>()) / done.len() as f64
        };

        let total = mean(|run| run.total);
        let share = |value: f64| 100.0 * value / total;
        let sandbox = mean(|run| run.sandbox) + mean(|run| run.teardown);
        let boot = mean(|run| run.buses)
            + mean(|run| run.boot)
            + mean(|run| run.reboot)
            + mean(|run| run.crash);
        let app = mean(|run| run.app) + mean(|run| run.reapp);
        let max = done.iter().map(|run| ms(run.total)).fold(0.0, f64::max);
        println!(
            "pilot {}/{runs} passed; mean {total:.0} ms, max {max:.0} ms; shares: sandbox {:.0}% \
             ({sandbox:.0} ms), boot {:.0}% ({boot:.0} ms), app {:.0}% ({app:.0} ms); leftovers {}",
            done.len(),
            share(sandbox),
            share(boot),
            share(app),
            done.iter().map(|run| run.leftovers).sum::<usize>(),
        );
    }

    Ok(failures == 0)
}

/// `journey-boot case NAME [--runs N]`: a ported case, N fresh sandboxes, wall ms per run.
fn ported(name: &str, runs: usize) -> std::io::Result<bool> {
    if !stilra_journey_boot::dmabuf::available(name) {
        println!("{name} skipped");
        return Ok(true);
    }

    let host = Host::from_env(&std::env::current_dir()?)?;
    let mut failures = 0;

    for index in 0..runs {
        match proflogs::run(&host, name, index) {
            Ok(took) => println!("{name} run {index:2} ok {:.0} ms", ms(took)),
            Err(error) => {
                failures += 1;
                println!("{name} run {index:2} FAILED: {error}");
            }
        }
    }

    println!("{name} {}/{runs} passed", runs - failures);

    Ok(failures == 0)
}

/// `journey-boot appsmisc CASE [--runs N]`: a group D case N times, wall time per run.
fn appsmisc(name: &str, runs: usize) -> std::io::Result<bool> {
    let host = Host::from_env(&std::env::current_dir()?)?;
    let mut failures = 0;

    for index in 0..runs {
        match appsmisc::run(&host, name, index) {
            Ok(time) => println!("{name} run {index:2} ok {:5.0} ms", ms(time)),
            Err(error) => {
                failures += 1;
                println!("{name} run {index:2} FAILED: {error}");
            }
        }
    }

    println!("{name}: {}/{runs} passed", runs - failures);

    Ok(failures == 0)
}

/// Run a case `runs` times in fresh sandboxes; `phases` formats one run's timings.
fn case<R>(
    name: &str,
    runs: usize,
    run: impl Fn(&Host, usize) -> std::io::Result<R>,
    total: impl Fn(&R) -> Duration,
    phases: impl Fn(&R) -> String,
) -> std::io::Result<bool> {
    let host = Host::from_env(&std::env::current_dir()?)?;
    let mut passed = 0;
    let mut max = 0.0f64;

    for index in 0..runs {
        match run(&host, index) {
            Ok(done) => {
                passed += 1;
                max = max.max(ms(total(&done)));
                println!(
                    "run {index:2} ok total {:6.0} ms | {}",
                    ms(total(&done)),
                    phases(&done)
                );
            }
            Err(error) => println!("run {index:2} FAILED: {error}"),
        }
    }

    println!("{name} {passed}/{runs} passed; max {max:.0} ms");

    Ok(passed == runs)
}

fn lock_idle(runs: usize) -> std::io::Result<bool> {
    case(
        "lock-idle",
        runs,
        lock_idle::run,
        |run| run.total,
        |run| {
            format!(
                "boot {:5.0} lock {:5.0} unlock {:5.0}",
                ms(run.boot),
                ms(run.lock),
                ms(run.unlock)
            )
        },
    )
}

fn greeter_login(runs: usize) -> std::io::Result<bool> {
    case(
        "greeter-login",
        runs,
        greeter_login::run,
        |run| run.total,
        |run| {
            format!(
                "greeter {:5.0} login {:5.0} session {:5.0}",
                ms(run.greeter),
                ms(run.login),
                ms(run.session)
            )
        },
    )
}

fn symbols(binary: &Path) -> std::io::Result<usize> {
    let bytes = std::fs::read(binary)?;
    let needle = b"stilra_test_control";

    Ok(bytes
        .windows(needle.len())
        .filter(|window| window == needle)
        .count())
}

fn repetitions(text: &str) -> std::io::Result<usize> {
    text.parse::<std::num::NonZeroUsize>()
        .map(usize::from)
        .map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "--runs requires a positive integer",
            )
        })
}

fn run(arguments: &[String]) -> std::io::Result<bool> {
    match arguments
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["agent", socket, logs] => agent::serve(Path::new(socket), Path::new(logs)).map(|()| true),
        ["pilot"] => pilot(1),
        ["pilot", "--runs", runs] => pilot(repetitions(runs)?),
        ["case", name] => ported(name, 1),
        ["case", name, "--runs", runs] => ported(name, repetitions(runs)?),
        ["gate", rest @ ..] => {
            let full = rest.contains(&"--full");
            let only_full = rest.contains(&"--full-only");
            if rest.iter().filter(|s| s.starts_with('-')).count() > 1
                || rest
                    .iter()
                    .any(|s| s.starts_with('-') && !matches!(*s, "--full" | "--full-only"))
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "expected --full or --full-only",
                ));
            }

            let mut names: Vec<String> = rest
                .iter()
                .filter(|arg| !matches!(**arg, "--full" | "--full-only"))
                .map(|arg| (*arg).to_owned())
                .collect();

            if only_full && names.is_empty() {
                names = proflogs::FULL_SUITE_ONLY
                    .iter()
                    .map(|name| (*name).to_owned())
                    .collect();
            }

            gate::run(&names, full)
        }
        ["lock-idle"] => lock_idle(1),
        ["lock-idle", "--runs", runs] => lock_idle(repetitions(runs)?),
        ["greeter-login"] => greeter_login(1),
        ["greeter-login", "--runs", runs] => greeter_login(repetitions(runs)?),
        ["flags"] => {
            let mounts = flags::Mounts {
                binaries: ".target/debug".into(),
                agent: ".target/debug/journey-boot".into(),
                home: "CASE/home".into(),
                runtime: "CASE/run".into(),
                logs: "CASE/logs".into(),
                fonts: Some("$JOURNEY_FONTS".into()),
                shell: "NIX/bash".into(),
                env: "NIX/env".into(),
            };

            for flag in flags::flags(&mounts, 1000) {
                let args: Vec<String> = flag
                    .args
                    .iter()
                    .map(|arg| arg.to_string_lossy().into_owned())
                    .collect();
                println!("{:<60} {}", args.join(" "), flag.reason);
            }

            Ok(true)
        }
        ["appsmisc", name] => appsmisc(name, 1),
        ["appsmisc", name, "--runs", runs] => appsmisc(name, repetitions(runs)?),
        ["symbols", binary] => {
            let count = symbols(Path::new(binary))?;
            println!("{count} control-protocol occurrences in {binary}");
            Ok(count == 0)
        }
        _ => Err(std::io::Error::other(
            "usage: journey-boot gate [--full|--full-only] [NAME...] | pilot [--runs N] \
             | lock-idle [--runs N] \
             | greeter-login [--runs N] | flags | symbols BINARY \
             | agent SOCKET LOGS",
        )),
    }
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();

    match run(&arguments) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("journey-boot: {error}");
            ExitCode::from(2)
        }
    }
}

#[test]
fn rejects_empty_runs_and_unknown_gate_modes() {
    for line in [
        "pilot --runs 0",
        "gate --fuller",
        "gate --full --full-only",
        "case logs --runs 0",
    ] {
        let error = run(&line
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>())
        .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    }
}
