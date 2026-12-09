//! `stilra`: control a running compositor.
//!
//! ```text
//! stilra hdr on|off|toggle|status [OUTPUT] [--persist]
//! stilra hdr report [OUTPUT]           complete HDR diagnostics text (EDID, KMS, signalling)
//! stilra hdr white NITS [OUTPUT] [--persist]    runtime SDR reference white (80-1000)
//! stilra hdr ab [SECONDS] [OUTPUT]     toggle every SECONDS (default 3) until interrupted
//! stilra hdr match [OUTPUT]            guided A/B: 2 s flips, +/- white, Enter keeps
//! stilra hdr compare [OUTPUT]          test card in SDR and HDR; answers into a report file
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

const USAGE: &str = concat!(
    "usage: stilra hdr on|off|toggle|status [OUTPUT] [--persist]\n",
    "       stilra hdr report [OUTPUT]\n",
    "       stilra hdr white NITS [OUTPUT] [--persist]\n",
    "       stilra hdr ab [SECONDS] [OUTPUT]\n",
    "       stilra hdr match [OUTPUT]\n",
    "       stilra hdr compare [OUTPUT]"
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

/// Guided A/B: flips HDR and SDR every 2 s. Type `+` or `-` (then Enter) to step the
/// HDR white by 10 nits, an empty line to keep it in the config, `q` to leave it unsaved.
fn guide(args: &[String]) -> Result<(), String> {
    let output = args
        .first()
        .map(|name| format!(" {name}"))
        .unwrap_or_default();
    let status = request(&format!("hdr status{output}"))?;
    let mut white = status
        .split_whitespace()
        .find_map(|word| {
            word.strip_prefix("white=")
                .or(word.strip_prefix("hdr-white="))
        })
        .and_then(|nits| nits.parse::<u16>().ok())
        .ok_or("cannot read the SDR white from hdr status")?;
    let mut gamut = None;
    let (keys, input) = std::sync::mpsc::channel::<String>();

    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if keys.send(line).is_err() {
                break;
            }
        }
    });
    println!(
        "flipping HDR/SDR every 2 s: + / - step white (now {white}), g flips gamut, \
         Enter keeps, q quits"
    );

    loop {
        println!("{}", request(&format!("hdr toggle{output}"))?);

        match input.recv_timeout(Duration::from_secs(2)) {
            Ok(key) if key.trim() == "q" => return Ok(()),
            Ok(key) if key.trim().is_empty() => {
                println!(
                    "{}",
                    request(&format!("hdr white {white}{output} --persist"))?
                );

                if let Some(gamut) = gamut {
                    println!("{}", request(&format!("hdr gamut {gamut} --persist"))?);
                }

                return Ok(());
            }
            Ok(key) if key.trim() == "g" => {
                let now = request(&format!("hdr status{output}"))?;

                let next = if now.contains("gamut=native") {
                    "srgb"
                } else {
                    "native"
                };

                gamut = Some(next);
                println!("{}", request(&format!("hdr gamut {next}{output}"))?);
            }
            Ok(key) => {
                let step = if key.trim() == "+" { 10 } else { -10 };
                white = (i32::from(white) + step).clamp(80, 1000) as u16;
                println!("{}", request(&format!("hdr white {white}{output}"))?);
            }
            Err(_) => {}
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    match args {
        [hdr, word, rest @ ..] if hdr == "hdr" && word == "compare" => compare::run(rest),
        [hdr, word, rest @ ..] if hdr == "hdr" && word == "match" => guide(rest),
        [hdr, ab_word, rest @ ..] if hdr == "hdr" && ab_word == "ab" => ab(rest),
        [hdr, ..] if hdr == "hdr" => {
            println!("{}", request(&args.join(" "))?);
            Ok(())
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
