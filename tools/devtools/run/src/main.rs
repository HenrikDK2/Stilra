//! `run CMD...`: run a command, log everything it prints, show only what failed.

mod compiler;
mod diff;
mod kind;
mod log;
mod queue;
mod report;
mod testlog;
mod wrap;

use std::fs::File;
use std::io::{self, Write as _};
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, ExitCode};
use std::time::Instant;

const HELP: &str = "\
run CMD...: log everything CMD prints; show one line on success, else only the failures.
The exit code is CMD's. Logs: target/run-logs/ (newest 30).
  compile errors, one line each   run cargo check
  lints                           run cargo clippy --all-targets
  failed tests and their output   run cargo nextest run
  compact patch, shown always     run git diff origin/dev
  short status, log, show         run git status | log | show (flags: as typed)
  counts per file, first matches  run rg -n TERM src
  files changed, else one line    run cargo fmt
  anything else                   run just gate";

/// Run `args` with both streams in `log`; shell-style codes for signals and failures to start.
pub fn execute(args: &[String], mut log: File) -> io::Result<i32> {
    let spawned = Command::new(&args[0])
        .args(&args[1..])
        .env("CARGO_TERM_COLOR", "never")
        .env("CARGO_TERM_PROGRESS_WHEN", "never")
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?)
        .spawn();
    match spawned {
        Ok(mut child) => {
            let status = child.wait()?;
            Ok(status
                .code()
                .unwrap_or_else(|| 128 + status.signal().unwrap_or(0)))
        }
        Err(error) => {
            writeln!(log, "run: cannot start {}: {error}", args[0])?;
            let denied = error.kind() == io::ErrorKind::PermissionDenied;
            Ok(if denied { 126 } else { 127 })
        }
    }
}

/// Run the command and build the report.
fn run(mut args: Vec<String>) -> io::Result<(String, i32)> {
    let command = args.join(" ");
    let kind = kind::detect(&args);
    if kind == kind::Kind::Fmt {
        return wrap::format(&args, &std::env::current_dir()?);
    }
    if let kind::Kind::Git(at) = kind {
        wrap::git_defaults(&mut args, at);
    }
    if let kind::Kind::Diff(at) = kind {
        // Colour and external diff tools would hide the patch from the parser.
        for flag in ["--no-ext-diff", "--no-color"] {
            args.insert(at + 1, flag.to_string());
        }
    }
    // Held until this function returns; the kernel frees it if we die first.
    let _slot = if kind::is_gate(&args) {
        Some(queue::acquire()?)
    } else {
        None
    };
    let (file, path) = log::create(&std::env::current_dir()?)?;
    let written = file.try_clone()?;
    let started = Instant::now();
    let code = execute(&args, written)?;
    let seconds = started.elapsed().as_secs_f64();
    let path = path.display().to_string();
    let bytes = std::fs::read(&path)?;
    let text = report::Run {
        kind,
        command: &command,
        code,
        log: &String::from_utf8_lossy(&bytes),
        log_path: &path,
        seconds,
    }
    .report();
    Ok((text, code))
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--") {
        args.remove(0);
    }
    let (text, code) = match args.first().map(String::as_str) {
        None => (HELP.to_string(), 2),
        Some("--help" | "-h") => (HELP.to_string(), 0),
        Some(_) => run(args).unwrap_or_else(|error| (format!("run: {error}"), 125)),
    };
    let mut out = io::stdout().lock();
    match writeln!(out, "{text}") {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => ExitCode::from(125),
        _ => ExitCode::from(u8::try_from(code).unwrap_or(1)),
    }
}
