//! `kit`: self-review tools for agents.

mod cargo;
mod changed;
mod iteration;
mod journeys;
mod load;
mod mutate;
mod profile;
mod slowest;
mod spawn;
mod timing;

use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

/// Appends formatted text to a report.
macro_rules! say {
    ($out:expr, $($arg:tt)*) => { $out.push_str(&format!($($arg)*)) };
}

/// Appends a formatted line to a report.
macro_rules! sayln {
    ($out:expr, $($arg:tt)*) => {{ $crate::say!($out, $($arg)*); $out.push('\n'); }};
}

pub(crate) use {say, sayln};

const HELP: &str = "\
Stilra self-review tools:
  just mutate FILE:LINE OLD NEW -- TEST_ARGS   do the tests catch this edit? (scratch copy)
  just iteration [--help]                      edit-to-answer timings in a scratch copy
  just load N -- CMD...                        CMD beside N busy loops; slowest tests
  just slowest [--base REF] [--min SECS]       changed crates' tests twice at once; slow ones
  just slowest --record NAME|missing|all       record by substring, unrecorded journeys or all
  just profile [--top N] -- CMD...             perf record CMD; hottest symbols";

/// What a tool returns: its exit code, or a message for a usage or setup error.
pub type Outcome = Result<u8, String>;

/// The repository root, which the Just recipes pass through `dev-env`.
pub fn root() -> Result<PathBuf, String> {
    std::env::var_os("KIT_ROOT")
        .map(PathBuf::from)
        .ok_or_else(|| "KIT_ROOT is unset; use the corresponding just recipe".to_string())
}

/// Splits `ARGS... -- CMD...`; the command must not be empty.
pub fn split_command(args: &[String]) -> Result<(&[String], &[String]), String> {
    let at = args
        .iter()
        .position(|arg| arg == "--")
        .ok_or("missing `--` before the command")?;
    let (before, after) = (&args[..at], &args[at + 1..]);
    if after.is_empty() {
        return Err("nothing after `--`".to_string());
    }
    Ok((before, after))
}

/// An exit code as one byte; codes outside 1..=255 (and signals) read as 1.
pub fn code_byte(code: i32) -> u8 {
    u8::try_from(code).unwrap_or(1)
}

/// Runs the named tool; its report goes into `out`, a usage or setup error becomes code 2.
fn dispatch(args: &[String], out: &mut String) -> u8 {
    let outcome = match args.split_first() {
        Some((tool, rest)) => match tool.as_str() {
            "mutate" => mutate::main(rest, out),
            "iteration" => iteration::main(rest, out),
            "load" => load::main(rest, out),
            "slowest" => slowest::main(rest, out),
            "profile" => profile::main(rest, out),
            "--help" | "-h" => {
                sayln!(out, "{HELP}");
                Ok(0)
            }
            other => Err(format!("unknown tool `{other}`\n{HELP}")),
        },
        None => Err(HELP.to_string()),
    };
    outcome.unwrap_or_else(|message| {
        sayln!(out, "kit: {message}");
        2
    })
}

/// The report goes to the file `KIT_REPORT` names (tools/devtools/review sets it, as execute hides
/// output), else to stdout.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = String::new();
    let code = dispatch(&args, &mut out);
    let written = match std::env::var_os("KIT_REPORT") {
        Some(path) => std::fs::write(&path, &out),
        None => std::io::stdout().lock().write_all(out.as_bytes()),
    };
    match written {
        Ok(()) => ExitCode::from(code),
        Err(error) => {
            eprintln!("kit: cannot write the report: {error}\n{out}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_string).collect()
    }

    #[test]
    fn splits_at_the_first_double_dash() {
        let args = words("4 -- cargo nextest run -- --exact");
        let (before, after) = split_command(&args).unwrap();
        assert_eq!(before, ["4"]);
        assert_eq!(after, words("cargo nextest run -- --exact"));
    }

    #[test]
    fn a_command_is_required() {
        assert!(split_command(&words("4 cargo")).is_err());
        assert!(split_command(&words("4 --")).is_err());
    }

    #[test]
    fn usage_errors_are_reported_with_code_2() {
        let mut out = String::new();
        assert_eq!(dispatch(&words("frobnicate"), &mut out), 2);
        assert!(out.starts_with("kit: unknown tool `frobnicate`"), "{out}");
        let mut out = String::new();
        assert_eq!(dispatch(&words("load four -- true"), &mut out), 2);
        assert!(out.contains("not a loop count"), "{out}");
        let mut out = String::new();
        assert_eq!(dispatch(&words("--help"), &mut out), 0);
        assert!(out.contains("just mutate"));
        assert!(out.contains("just slowest --record NAME|missing|all"));
    }

    #[test]
    fn signals_and_large_codes_read_as_failure() {
        assert_eq!(code_byte(0), 0);
        assert_eq!(code_byte(100), 100);
        assert_eq!(code_byte(-1), 1);
        assert_eq!(code_byte(300), 1);
    }
}
