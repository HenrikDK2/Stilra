//! The `stilra-profile` command line: subcommands, flags and exit codes.

mod args;
mod loss;

use crate::record::{Options, record};
use crate::session::Session;
use crate::{bundle, host, rolling};
use args::{Parsed, USAGE, parse};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Run the CLI on `argv[1:]`; errors are printed by the caller as `stilra-profile: {error}`.
pub fn run(argv: &[String]) -> io::Result<u8> {
    match argv.first().map(String::as_str) {
        Some("_rolling") => return rolling_command(argv),
        Some("sandbox") => return crate::sandbox::run(&argv[1..]).map(|_| 0),
        _ => {}
    }

    match parse(argv) {
        Ok(Some(parsed)) => dispatch(&parsed),
        Ok(None) => {
            print!("{USAGE}");
            Ok(0)
        }
        Err(message) => {
            eprint!("stilra-profile: {message}\n{USAGE}");
            Ok(2)
        }
    }
}

/// `_rolling REASON SINCE [stop]`, run by the window manager.
fn rolling_command(argv: &[String]) -> io::Result<u8> {
    let session = Session::new()?;
    let stop = argv.get(3).is_some_and(|word| word == "stop");

    let result = match (argv.get(1), argv.get(2)) {
        (Some(reason), Some(since)) => {
            let cutoff = since
                .trim()
                .parse()
                .map_err(|_| host::value_error(format!("invalid monotonic time {since:?}")));
            cutoff.and_then(|cutoff| rolling::flight_recorder(&session, reason, cutoff))
        }
        _ => Err(io::Error::other("list index out of range")),
    };

    if stop {
        // On-demand window: recording ends once the profile is saved.
        session.request("stop", None)?;
    }

    result.map(|()| 0)
}

fn finish(path: &Path, parsed: &Parsed) {
    println!("{}", path.display());

    if let Some(warning) = loss::warning(path) {
        eprintln!("{warning}");
    }

    if !parsed.no_zip
        && let Some(archive) = bundle::publish(path)
    {
        eprintln!("zip: {}", archive.display());
    }
}

fn directory(parsed: &Parsed) -> PathBuf {
    host::normalized(Path::new(parsed.positional.as_deref().unwrap_or_default()))
}

fn options(parsed: &Parsed) -> Options<'_> {
    Options {
        perf: parsed.perf,
        workload: parsed.workload.as_deref(),
    }
}

fn dispatch(parsed: &Parsed) -> io::Result<u8> {
    match parsed.command {
        "_worker" => {
            record(&Session::new()?, &options(parsed))?;
            return Ok(0);
        }
        "report" => {
            let path = directory(parsed);
            let path = if path.is_file() {
                crate::session_segments::unpack(&path)?
            } else {
                path
            };
            let data = crate::report::report(&path, None)?;

            if let Some(peer) = &parsed.peer {
                let peer = host::normalized(Path::new(peer));
                let peer = if peer.is_file() {
                    crate::session_segments::unpack(&peer)?
                } else {
                    peer
                };
                let other = crate::report::report(&peer, None)?;
                crate::scores::write_pair(&path, &peer, &data, &other)?;
            }

            println!("{}", path.display());
            return Ok(0);
        }
        _ => {}
    }

    let session = Session::new()?;

    match parsed.command {
        "start" => return start(parsed),
        "trim" => println!("{}", session.exchange("trim", None)?.1),
        _ => {
            // The prompt runs while the collector finalizes, not inside the recorded window.
            let path = session
                .command_then("stop", || {
                    parsed
                        .workload
                        .as_deref()
                        .and_then(crate::workload::clean)
                        .or_else(|| crate::workload::ask(true))
                })?
                .ok_or_else(|| host::value_error("no profile active for this display"))?;

            if path.is_empty() {
                return Err(host::value_error(
                    "profile finalization failed; see collector stderr",
                ));
            }

            finish(Path::new(&path), parsed);
        }
    }

    Ok(0)
}

/// Detach a `_worker` collector and print the capture directory it reports once ready.
fn start(parsed: &Parsed) -> io::Result<u8> {
    let mut command = Command::new(std::env::current_exe()?);
    command.arg("_worker");

    if parsed.perf {
        command.arg("--perf");
    }

    if let Some(workload) = &parsed.workload {
        command.args(["--workload", workload]);
    }

    command.stdin(Stdio::null()).stdout(Stdio::piped());
    stilra_sys::inherit::new_session(&mut command);
    let mut child = command.spawn()?;
    let mut line = String::new();

    if let Some(stdout) = child.stdout.take() {
        BufReader::new(stdout).read_line(&mut line)?;
    }

    let path = line.trim();

    if path.is_empty() {
        let status = child.wait()?;
        // `child.wait() or 1`; a signal death is a negative return code.
        let code = status
            .code()
            .or_else(|| {
                std::os::unix::process::ExitStatusExt::signal(&status).map(|signal| -signal)
            })
            .unwrap_or(0);
        return Ok(if code == 0 { 1 } else { code as u8 });
    }

    println!("{path}");

    Ok(0)
}
