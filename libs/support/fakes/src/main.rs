//! `stilra-fakes udisks ADDRESS DEVICE MOUNT` and `stilra-fakes pulse SOCKET [--microphone]
//! [--dashboard] [--device-list] [--key-feedback]`: the Python peers' command lines and output lines, served by
//! the library fakes. Both print `ready` once they serve.

mod stress;
use std::io::{BufRead, Write};
use std::path::Path;
use stilra_fakes::pulse::{Pulse, PulseConfig};
use stilra_fakes::pulse_answer::Event;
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

/// The raw X11 clients: `x11-activate CLASS FIFO`, `x11-buttons CLASS LOG [bare]`,
/// `x11-cursor CLASS FIFO [bare]`, `x11-dri3 CLASS FIFO RESULT`,
/// `x11-clipboard CLASS FIFO LOG own TEXT|paste`.
fn x11(client: &str, arguments: &[String]) -> std::io::Result<()> {
    use stilra_fakes::x11_clients as clients;

    let path = |at: usize| Path::new(arguments.get(at).map_or("", String::as_str));
    let bare = arguments.get(2).is_some_and(|word| word == "bare");

    let [label, _, ..] = arguments else {
        return Err(std::io::Error::other("usage: x11-CLIENT CLASS FILE ..."));
    };

    let x = stilra_fakes::x11::X::from_env()?;

    match client {
        "x11-activate" => clients::activate(x, label, path(1)),
        "x11-buttons" => clients::buttons(x, label, path(1), bare),
        "x11-cursor" => clients::cursor(x, label, path(1), bare),
        "x11-clipboard" => match arguments.get(3).map(String::as_str) {
            Some("own") => stilra_fakes::x11_clipboard::own(
                x,
                label,
                path(1),
                path(2),
                arguments.get(4).map_or("", String::as_str),
            ),
            _ => stilra_fakes::x11_clipboard::paste(x, label, path(1), path(2)),
        },
        _ => clients::dri3(x, label, path(1), path(2)),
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
        Some("udisks") => udisks(&arguments[1..]),
        Some("pulse") => pulse(&arguments[1..]),
        Some("stress-dialog") => stress::run(&arguments[1..]),
        Some("zerotier") => zerotier(&arguments[1..]),
        Some("wl-window") => wl_window(&arguments[1..]),
        Some(client @ ("x11-activate" | "x11-buttons" | "x11-cursor" | "x11-dri3")) => {
            x11(client, &arguments[1..])
        }
        _ => Err(std::io::Error::other(
            "usage: stilra-fakes udisks|pulse|zerotier|wl-window|x11-activate|x11-buttons|\
             x11-cursor|x11-dri3 ...",
        )),
    };

    if let Err(error) = result {
        eprintln!("stilra-fakes: {error}");
        std::process::exit(1);
    }
}
