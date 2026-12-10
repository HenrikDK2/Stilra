//! The `stilra-profile` command line (cli.py): same subcommands, flags, texts and exit codes.

mod args;
mod specs;

use crate::json::{Style, dumps};
use crate::record::{Options, record};
use crate::session::Session;
use crate::{ab, bundle, host, rolling};
use args::{Exit, Parsed, error, parse};
use specs::{COMMANDS, MAIN_HELP, MAIN_USAGE};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Run the CLI on `argv[1:]`; errors are printed by the caller as `stilra-profile: {error}`.
pub fn run(argv: &[String]) -> io::Result<u8> {
    match argv.first().map(String::as_str) {
        Some("_rolling") => return rolling_command(argv),
        Some("sandbox") => return crate::sandbox::run(&argv[1..]).map(|_| 0),
        Some("token-name") => return crate::sandbox::token_names(&argv[1..]),
        Some("_worker") => {
            let options = match parse(&specs::WORKER, &argv[1..]) {
                Ok(parsed) if parsed.extras.is_empty() => parsed,
                Ok(parsed) => {
                    return Ok(exit(&unrecognized(
                        specs::WORKER.usage,
                        specs::WORKER.prog,
                        &parsed.extras,
                    )));
                }
                Err(early) => return Ok(exit(&early)),
            };

            let workload = options.one("workload");
            record(
                &Session::new()?,
                &Options {
                    duration: None,
                    ready: true,
                    perf: options.flag("perf"),
                    workload,
                },
            )?;
            return Ok(0);
        }
        _ => {}
    }

    match command_line(argv) {
        Ok((command, parsed)) => dispatch(command, &parsed),
        Err(early) => Ok(exit(&early)),
    }
}

fn exit(early: &Exit) -> u8 {
    match early {
        Exit::Help(text) => {
            print!("{text}");
            0
        }
        Exit::Error(text) => {
            eprint!("{text}");
            2
        }
    }
}

fn unrecognized(usage: &str, prog: &str, extras: &[String]) -> Exit {
    error(
        usage,
        prog,
        &format!("unrecognized arguments: {}", extras.join(" ")),
    )
}

fn main_error(message: &str) -> Exit {
    error(MAIN_USAGE, "stilra-profile", message)
}

/// The top-level parser: `-h`, then the required subcommand, which takes the remaining arguments.
fn command_line(argv: &[String]) -> Result<(&'static str, Parsed), Exit> {
    let mut extras: Vec<String> = Vec::new();
    let mut dashdash = false;

    for (at, text) in argv.iter().enumerate() {
        if text == "--" && !dashdash {
            dashdash = true;
            continue;
        }

        let option = !dashdash && text.starts_with('-') && text != "-";

        if option && (text == "-h" || text.len() >= 3 && "--help".starts_with(text.as_str())) {
            return Err(Exit::Help(MAIN_HELP.to_owned()));
        }

        if option {
            extras.push(text.clone());
            continue;
        }

        let Some(command) = COMMANDS.iter().find(|name| **name == text) else {
            let choices: Vec<String> = COMMANDS
                .iter()
                .map(|name| crate::py::repr_str(name))
                .collect();
            let message = format!(
                "argument command: invalid choice: {} (choose from {})",
                crate::py::repr_str(text),
                choices.join(", ")
            );
            return Err(main_error(&message));
        };

        let mut parsed = parse(specs::spec(command), &argv[at + 1..])?;
        extras.append(&mut parsed.extras);

        if !extras.is_empty() {
            return Err(unrecognized(MAIN_USAGE, "stilra-profile", &extras));
        }

        return Ok((command, parsed));
    }

    Err(main_error("the following arguments are required: command"))
}

/// `int(text)`: whitespace, a sign and digit-separating underscores are allowed.
fn py_int(text: &str) -> io::Result<i64> {
    let trimmed = text.trim();
    let digits = trimmed.trim_start_matches(['+', '-']);
    let valid = trimmed.len() - digits.len() <= 1
        && !digits.is_empty()
        && !digits.starts_with('_')
        && !digits.ends_with('_')
        && !digits.contains("__")
        && digits
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'_');

    match valid.then(|| trimmed.replace('_', "").parse::<i64>()) {
        Some(Ok(number)) => Ok(number),
        _ => Err(host::value_error(format!(
            "invalid literal for int() with base 10: {}",
            crate::py::repr_str(text)
        ))),
    }
}

/// `_rolling REASON SINCE [stop]`, run by the window manager.
fn rolling_command(argv: &[String]) -> io::Result<u8> {
    let session = Session::new()?;
    let stop = argv.get(3).is_some_and(|word| word == "stop");

    let result = match (argv.get(1), argv.get(2)) {
        (Some(reason), Some(since)) => {
            py_int(since).and_then(|cutoff| rolling::flight_recorder(&session, reason, cutoff))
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

    if !parsed.flag("no_zip")
        && let Some(archive) = bundle::publish(path)
    {
        eprintln!("zip: {}", archive.display());
    }
}

fn directory(parsed: &Parsed) -> PathBuf {
    host::normalized(Path::new(parsed.one("directory").unwrap_or_default()))
}

fn dispatch(command: &str, parsed: &Parsed) -> io::Result<u8> {
    match command {
        "ab" => return compare(parsed),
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

    let session = Session::new()?;

    match command {
        "record" => {
            let duration = parsed.one("duration").and_then(specs::duration);
            let options = Options {
                duration,
                ready: false,
                perf: parsed.flag("perf"),
                workload: parsed.one("workload"),
            };

            finish(&record(&session, &options)?, parsed);
        }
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

fn compare(parsed: &Parsed) -> io::Result<u8> {
    let min_percent = parsed
        .one("min_percent")
        .and_then(specs::py_float)
        .unwrap_or(2.0);

    if !min_percent.is_finite() || min_percent < 0.0 {
        return Ok(exit(&main_error(
            "--min-percent must be finite and nonnegative",
        )));
    }

    let paths =
        |dest: &str| -> Vec<PathBuf> { parsed.many(dest).iter().map(PathBuf::from).collect() };
    let result = ab::ab(&paths("baseline"), &paths("candidate"), min_percent)?;
    println!(
        "{}",
        if parsed.flag("markdown") {
            ab::markdown(&result)
        } else {
            dumps(&result, Style::Indent)
        }
    );

    Ok(match result["status"].as_str() {
        Some("invalid") => 2,
        Some("regression") => 1,
        _ => 0,
    })
}

/// Detach a `_worker` collector and print the capture directory it reports once ready.
fn start(parsed: &Parsed) -> io::Result<u8> {
    let mut command = Command::new(std::env::current_exe()?);
    command.arg("_worker");

    if parsed.flag("perf") {
        command.arg("--perf");
    }

    if let Some(workload) = parsed.one("workload") {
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

#[cfg(test)]
mod tests {
    use super::py_int;

    #[test]
    fn ints_follow_python() {
        assert_eq!(py_int(" 1_000 ").unwrap(), 1000);
        assert_eq!(py_int("-5").unwrap(), -5);
        assert_eq!(
            py_int("x").unwrap_err().to_string(),
            "invalid literal for int() with base 10: 'x'"
        );
        assert!(py_int("1__0").is_err());
        assert!(py_int("+-1").is_err());
    }
}
