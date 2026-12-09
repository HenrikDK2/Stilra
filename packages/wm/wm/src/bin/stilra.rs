//! `stilra`: control a running compositor.
//!
//! ```text
//! stilra hdr on|auto|off|toggle [OUTPUT] [--persist]
//! stilra hdr status [OUTPUT] [--verbose]
//! stilra hdr report [OUTPUT]           complete HDR diagnostics text (EDID, KMS, signalling)
//! stilra hdr white NITS [OUTPUT] [--persist]    runtime SDR reference white (80-1000)
//! stilra hdr gamut native|srgb [OUTPUT] [--persist]    SDR gamut
//! stilra hdr metadata content|none|capped [OUTPUT]     runtime InfoFrame variant
//! stilra hdr ab [SECONDS] [OUTPUT]     toggle every SECONDS (default 3) until interrupted
//! stilra hdr compare [OUTPUT]          test card in SDR and HDR; answers into a report file
//! stilra shortcuts [manage [APP]]      list apps' global shortcuts; open the trigger editor
//! ```
//! The socket is `$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY.stilra-ctl`, or `$STILRA_CTL`.

use std::{
    env,
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    process::ExitCode,
    time::Duration,
};

#[path = "stilra/compare.rs"]
mod compare;
#[path = "stilra/shortcuts.rs"]
mod shortcuts;

const USAGE: &str = concat!(
    "usage: stilra hdr on|auto|off|toggle [OUTPUT] [--persist]\n",
    "       stilra hdr status [OUTPUT] [--verbose]\n",
    "       stilra hdr report [OUTPUT]\n",
    "       stilra hdr white NITS [OUTPUT] [--persist]\n",
    "       stilra hdr gamut native|srgb [OUTPUT] [--persist]\n",
    "       stilra hdr metadata content|none|capped [OUTPUT]\n",
    "       stilra hdr ab [SECONDS] [OUTPUT]\n",
    "       stilra hdr compare [OUTPUT]\n",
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

fn ab(args: &[String]) -> Result<(), String> {
    let seconds = match args.first().map(|word| word.parse::<f64>()) {
        Some(Ok(seconds)) if seconds >= 0.5 && seconds.is_finite() => seconds,
        Some(_) => return Err("SECONDS must be a number of at least 0.5".into()),
        None => 3.,
    };

    let output = args
        .get(1)
        .map(|name| format!(" {name}"))
        .unwrap_or_default();

    loop {
        println!("{}", request(&format!("hdr toggle{output}"))?);
        std::thread::sleep(Duration::from_secs_f64(seconds));
    }
}

fn run(args: &[String]) -> Result<(), String> {
    match args {
        [hdr, word, rest @ ..] if hdr == "hdr" && word == "compare" => compare::run(rest),
        [hdr, ab_word, rest @ ..] if hdr == "hdr" && ab_word == "ab" => ab(rest),
        [hdr, ..] if hdr == "hdr" => {
            println!("{}", request(&args.join(" "))?);
            Ok(())
        }
        [word, rest @ ..] if word == "shortcuts" => shortcuts::run(rest),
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
