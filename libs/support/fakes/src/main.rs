//! `stilra-fakes pulse SOCKET [--microphone] [--dashboard] [--device-list] [--key-feedback]`,
//! `zerotier`, `stress-dialog` and `wl-window`: the stress run's peers, served by the library
//! fakes. `logind`: the login service of the monitor test. They print `ready` (or `mapped`) once they serve.

mod stress;
use std::io::Write;
use std::path::Path;
use stilra_fakes::pulse::{Pulse, PulseConfig};
use stilra_fakes::pulse_answer::Event;

fn ready() {
    println!("ready");
    let _ = std::io::stdout().flush();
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
        let event = fake.next_event();
        // Keep the indicator's subscription current across successive key
        // presses. Other journeys control their own subscription events.
        if has("--key-feedback") && matches!(event, Event::Volume(_) | Event::SinkMuted(_)) {
            fake.emit(0x10, 1);
        }
        println!("{}", event.line());
        let _ = std::io::stdout().flush();
    }
}

/// `wl-window APP_ID [--title T] [--size WxH] [--color RRGGBB]`: prints `mapped` once drawn.
fn wl_window(arguments: &[String]) -> std::io::Result<()> {
    let options = stilra_fakes::wl_window::Options::parse(arguments)?;

    stilra_fakes::wl_window::run(&options, || {
        println!("mapped");
        let _ = std::io::stdout().flush();
    })
}

/// `logind`: the login service on `DBUS_SYSTEM_BUS_ADDRESS`.
fn logind() -> std::io::Result<()> {
    let address = std::env::var("DBUS_SYSTEM_BUS_ADDRESS").map_err(std::io::Error::other)?;

    stilra_fakes::logind::serve(&address, ready)
}

/// `zerotier DIR [PERIOD_MS]`: the unit on `DBUS_SYSTEM_BUS_ADDRESS`, state files in DIR.
fn zerotier(arguments: &[String]) -> std::io::Result<()> {
    let [directory, rest @ ..] = arguments else {
        return Err(std::io::Error::other("usage: zerotier DIR [PERIOD_MS]"));
    };
    let address = std::env::var("DBUS_SYSTEM_BUS_ADDRESS").map_err(std::io::Error::other)?;
    let period = rest
        .first()
        .map_or(Ok(1500), |text| text.parse())
        .map_err(std::io::Error::other)?;

    stilra_fakes::zerotier::serve(
        &address,
        Path::new(directory),
        std::time::Duration::from_millis(period),
        ready,
    )
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();

    let result = match arguments.first().map(String::as_str) {
        Some("pulse") => pulse(&arguments[1..]),
        Some("stress-dialog") => stress::run(&arguments[1..]),
        Some("zerotier") => zerotier(&arguments[1..]),
        Some("logind") => logind(),
        Some("wl-window") => wl_window(&arguments[1..]),
        _ => Err(std::io::Error::other(
            "usage: stilra-fakes pulse|zerotier|logind|stress-dialog|wl-window ARGUMENTS",
        )),
    };

    if let Err(error) = result {
        eprintln!("stilra-fakes: {error}");
        std::process::exit(1);
    }
}
