//! `stilra-fakes udisks ADDRESS DEVICE MOUNT` and `stilra-fakes pulse SOCKET [--microphone]
//! [--dashboard] [--device-list]`: the Python peers' command lines and output lines, served by
//! the library fakes. Both print `ready` once they serve.

use std::io::{BufRead, Write};
use std::path::Path;
use stilra_fakes::pulse::{Pulse, PulseConfig};
use stilra_fakes::udisks::Udisks;

fn ready() {
    println!("ready");
    let _ = std::io::stdout().flush();
}

/// `OpenDevice` prints `opened` and answers after a `go` line on stdin.
fn udisks(arguments: &[String]) -> std::io::Result<()> {
    let [address, device, mount] = arguments else {
        return Err(std::io::Error::other("usage: udisks ADDRESS DEVICE MOUNT"));
    };

    let fake = Udisks::start(address, device, mount, true)?;
    ready();

    let mut lines = std::io::stdin().lock().lines();

    loop {
        fake.take_call("OpenDevice");
        println!("opened");
        let _ = std::io::stdout().flush();

        let line = lines.next().transpose()?;

        if line.as_deref() != Some("go") {
            return Err(std::io::Error::other("expected `go` on stdin"));
        }

        fake.release_open();
    }
}

fn pulse(arguments: &[String]) -> std::io::Result<()> {
    let [socket, flags @ ..] = arguments else {
        return Err(std::io::Error::other("usage: pulse SOCKET [flags]"));
    };

    let has = |flag: &str| flags.iter().any(|candidate| candidate == flag);
    let config = PulseConfig::from_env(
        has("--microphone"),
        has("--dashboard"),
        has("--device-list"),
    );
    let fake = Pulse::start(
        Path::new(socket),
        config,
        std::env::var_os("WM_BENCH_WATCHERS").is_some(),
    )?;
    ready();

    loop {
        println!("{}", fake.next_event().line());
        let _ = std::io::stdout().flush();
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();

    let result = match arguments.first().map(String::as_str) {
        Some("udisks") => udisks(&arguments[1..]),
        Some("pulse") => pulse(&arguments[1..]),
        _ => Err(std::io::Error::other(
            "usage: stilra-fakes udisks|pulse ...",
        )),
    };

    if let Err(error) = result {
        eprintln!("stilra-fakes: {error}");
        std::process::exit(1);
    }
}
