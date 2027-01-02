//! `stilra`: control a running compositor.
//!
//! ```text
//! stilra hdr on|auto|off|toggle [OUTPUT] [--persist]
//! stilra hdr status [OUTPUT]
//! stilra output [status [MONITOR]]     list the monitors
//! stilra output on|off|primary MONITOR [--persist]
//! stilra output scale|position|mode VALUE MONITOR [--persist]
//! stilra config check [PATH]            validate a settings file without a compositor
//! stilra config default                print the default settings
//! stilra report [--crash | --profile DIR]   issue-report zip in HOME
//! stilra shortcuts [manage [APP]]      list apps' global shortcuts; open the trigger editor
//! ```
//! The socket is `$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY.stilra-ctl`, or `$STILRA_CTL`.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

use std::{
    env,
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    process::ExitCode,
    time::Duration,
};

mod report;
mod shortcuts;

/// Failure returned by `stilra` CLI subcommands.
#[derive(Debug)]
pub(crate) enum CliError {
    Message(&'static str),
    Io(Option<&'static str>, std::io::Error),
    Portal(String, String),
}

impl std::fmt::Display for CliError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Message(text) => out.write_str(text),
            Self::Io(Some(ctx), source) => write!(out, "{ctx}: {source}"),
            Self::Io(None, source) => write!(out, "{source}"),
            Self::Portal(name, text) => {
                out.write_str(format!("{name} {text} (is the portal running?)").trim())
            }
        }
    }
}

impl std::error::Error for CliError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(_, source) => Some(source),
            _ => None,
        }
    }
}

const USAGE: &str = concat!(
    "usage: stilra hdr on|auto|off|toggle [OUTPUT] [--persist]\n",
    "       stilra hdr status [OUTPUT]\n",
    "       stilra output [status [MONITOR]]\n",
    "       stilra output on|off|primary MONITOR [--persist]\n",
    "       stilra output scale|position|mode VALUE MONITOR [--persist]\n",
    "       stilra config check [PATH]\n",
    "       stilra config default\n",
    "       stilra report [--crash | --profile DIR]\n",
    "       stilra shortcuts [manage [APP]]"
);

fn socket() -> Result<PathBuf, String> {
    if let Some(path) = env::var_os("STILRA_CTL") {
        return Ok(path.into());
    }

    let display = env::var_os("WAYLAND_DISPLAY").ok_or("WAYLAND_DISPLAY is not set")?;
    let display = PathBuf::from(display);

    if display.is_absolute() {
        return Ok(PathBuf::from(format!("{}.stilra-ctl", display.display())));
    }

    let runtime = env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set")?;

    Ok(PathBuf::from(runtime).join(format!("{}.stilra-ctl", display.display())))
}

/// Sends one request line; the reply is `ok <text>` or `err <text>`.
fn request(line: &str) -> Result<String, String> {
    let path = socket()?;
    let mut stream = UnixStream::connect(&path)
        .map_err(|error| format!("{}: {error} (is the compositor running?)", path.display()))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(15)))
        .and_then(|()| writeln!(stream, "{line}"))
        .map_err(|error| error.to_string())?;
    let mut reply = String::new();
    stream
        .read_to_string(&mut reply)
        .map_err(|error| error.to_string())?;
    let reply = reply.trim_end();

    if let Some(text) = reply.strip_prefix("ok ") {
        Ok(text.to_owned())
    } else {
        Err(reply.strip_prefix("err ").unwrap_or(reply).to_owned())
    }
}

/// `config check [PATH]` and `config default`; they never touch the control socket.
fn config(args: &[String]) -> Result<(), String> {
    match args {
        [word] if word == "default" => {
            print!("{}", wm::default_config());
            Ok(())
        }
        [word, rest @ ..] if word == "check" && rest.len() <= 1 => {
            let warnings = wm::check_config(rest.first().map(PathBuf::from))
                .map_err(|errors| errors.join("\n"))?;

            for warning in warnings {
                eprintln!("warning: {warning}");
            }

            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

fn run(args: &[String]) -> Result<(), String> {
    match args {
        [word, ..] if word == "hdr" || word == "output" => {
            println!("{}", request(&args.join(" "))?);
            Ok(())
        }
        [word, rest @ ..] if word == "config" => config(rest),
        [word, rest @ ..] if word == "report" => {
            report::run(rest, request).map_err(|error| error.to_string())
        }
        [word, rest @ ..] if word == "shortcuts" => {
            shortcuts::run(rest).map_err(|error| error.to_string())
        }
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("stilra: {error}");
            ExitCode::FAILURE
        }
    }
}
