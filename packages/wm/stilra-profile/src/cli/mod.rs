//! The `stilra-profile` command line: subcommands, flags and exit codes.

mod args;

use crate::record::{Options, record};
use crate::session::Session;
use crate::{bundle, host, rolling};
use args::{Parsed, USAGE, duration, parse};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Run the CLI on `argv[1:]`; errors are printed by the caller as `stilra-profile: {error}`.
pub fn run(argv: &[String]) -> io::Result<u8> {
    match argv.first().map(String::as_str) {
        Some("_rolling") => return rolling_command(argv),
        Some("sandbox") => return crate::sandbox::run(&argv[1..]).map(|_| 0),
        Some("token-name") => return crate::sandbox::token_names(&argv[1..]),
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

    if !parsed.no_zip
        && let Some(archive) = bundle::publish(path)
    {
        eprintln!("zip: {}", archive.display());
    }
}

fn directory(parsed: &Parsed) -> PathBuf {
    host::normalized(Path::new(parsed.positional.as_deref().unwrap_or_default()))
}

fn options(parsed: &Parsed, duration: Option<f64>, ready: bool) -> Options<'_> {
    Options {
        duration,
        ready,
        perf: parsed.perf,
        workload: parsed.workload.as_deref(),
    }
}

fn dispatch(parsed: &Parsed) -> io::Result<u8> {
    match parsed.command {
        "_worker" => {
            record(&Session::new()?, &options(parsed, None, true))?;
            return Ok(0);
        }
        "bundle" => {
            let Some(archive) = bundle::publish(&directory(parsed)) else {
                return Ok(1);
            };

            println!("{}", archive.display());
            return Ok(0);
        }
        "report" => {
            let path = directory(parsed);
            crate::report::report(&path, None)?;
            println!("{}", path.display());
            return Ok(0);
        }
        _ => {}
    }

    let seconds = parsed.positional.as_deref().and_then(duration);

    if parsed.command == "record" && seconds.is_none() {
        eprint!("stilra-profile: record: expected a duration between 0 and 86400 seconds\n{USAGE}");
        return Ok(2);
    }

    let session = Session::new()?;

    match parsed.command {
        "record" => finish(&record(&session, &options(parsed, seconds, false))?, parsed),
        "start" => return start(parsed),
        "trim" => println!("{}", session.exchange("trim", None)?.1),
        "status" => println!(
            "{}",
            session
                .command("status")?
                .filter(|text| !text.is_empty())
                .as_deref()
                .unwrap_or("inactive")
        ),
        _ => {
            let path = session
                .command("stop")?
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
