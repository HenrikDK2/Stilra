//! Private service fixtures for panel flows: NetworkManager, BlueZ, an MPRIS player and a
//! notification sender, each on its own bus connection.
//!
//! `panel-fixtures [nm] [bluez] [mpris] [notify] [power[:percent]]` runs the named
//! fixtures (all when none is named) on the buses named by `DBUS_SYSTEM_BUS_ADDRESS`
//! and `DBUS_SESSION_BUS_ADDRESS`.
//! Use `battery` for UPower without the logind fixture.
//! Stdout gets one line per event, so a flow blocks on what the panel did:
//! `ready <fixture>` once the fixture serves, then `nm ...`, `bluez ...`, `mpris ...`,
//! `notify ...` lines for every command and signal the panel causes.

use std::os::fd::AsFd;
use stilra_dbus::{Connection, DO_NOT_QUEUE, Kind, Message};
use stilra_sys::event::Poll;

mod bluez;
mod mpris;
mod network;
mod network_profiles;
mod notify;
mod power;
mod wire;

/// One scripted bus peer.
pub trait Service {
    /// Fixture name used on the command line and in `ready` lines.
    fn label(&self) -> &'static str;

    /// Well-known name to claim, if any.
    fn bus_name(&self) -> Option<&'static str>;

    /// True for the system bus, false for the session bus.
    fn system(&self) -> bool;

    /// Runs once the name is owned (at once without a name).
    fn start(&mut self, _bus: &mut Connection) {}

    fn handle(&mut self, bus: &mut Connection, message: &Message);
}

/// Prints one event line.
pub fn log(label: &str, event: impl std::fmt::Display) {
    println!("{label} {event}");
}

pub fn bench_milestone(name: &str) {
    if std::env::var_os("WM_BENCH_WATCHERS").is_some() {
        log(name, stilra_sys::time::monotonic_ns());
    }
}

struct Peer {
    bus: Connection,
    service: Box<dyn Service>,
    name_request: Option<u32>,
}

/// Backlight directory of the `power` fixture (`brightness` and `max_brightness` files), set
/// up by the fixture and read by the panel through `WM_PANEL_BACKLIGHT_ROOT`.
fn backlight() -> power::Login {
    let maximum = std::env::var("WM_TEST_PANEL_MAX_BRIGHTNESS").map_or(100, |text| {
        text.parse::<u32>().expect("invalid backlight maximum")
    });
    assert!(maximum > 0);
    let initial = std::env::var("WM_TEST_PANEL_DEFAULT_BRIGHTNESS").map_or(maximum / 2, |text| {
        text.parse::<u32>().expect("invalid initial brightness")
    });
    let root = std::env::var("WM_PANEL_BACKLIGHT_ROOT").unwrap_or_default();
    let device = std::path::Path::new(&root).join("panel");

    let login = power::Login {
        backlight: device.join("brightness"),
        maximum,
    };
    if !root.is_empty() {
        std::fs::create_dir_all(&device).unwrap();
        std::fs::write(device.join("max_brightness"), maximum.to_string()).unwrap();
        std::fs::write(&login.backlight, login.value(initial)).unwrap();
    }

    login
}

/// Fixtures named by `arguments`; `power:15` sets the battery percent.
fn selected(arguments: &[String]) -> Vec<Box<dyn Service>> {
    let percent = arguments
        .iter()
        .find_map(|argument| argument.strip_prefix("power:")?.parse().ok())
        .unwrap_or(72.0);
    let arguments: Vec<&str> = arguments
        .iter()
        .map(|argument| argument.split(':').next().unwrap_or_default())
        .collect();
    let mut all: Vec<Box<dyn Service>> = vec![
        Box::new(network::Network::new()),
        Box::new(bluez::Bluez::new()),
        Box::new(mpris::Player::new()),
        Box::new(notify::Notifier::new()),
        Box::new(power::Battery::new(percent)),
    ];

    if arguments.is_empty() || arguments.contains(&"power") {
        all.push(Box::new(backlight()));
    }

    all.into_iter()
        .filter(|service| {
            let label = service.label();
            arguments.is_empty()
                || arguments.contains(&label)
                || (label == "power" && arguments.contains(&"battery"))
        })
        .collect()
}

fn connect(service: &dyn Service) -> Result<Connection, Box<dyn std::error::Error>> {
    Ok(if service.system() {
        Connection::system()?
    } else {
        Connection::session()?
    })
}

fn bus_closed(error: &std::io::Error) -> bool {
    use std::io::ErrorKind::{BrokenPipe, ConnectionReset, UnexpectedEof};
    matches!(error.kind(), UnexpectedEof | ConnectionReset | BrokenPipe)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let poll = Poll::new()?;
    let mut peers = Vec::new();

    for (token, service) in selected(&arguments).into_iter().enumerate() {
        let mut bus = connect(service.as_ref())?;
        poll.watch(bus.as_fd(), token as u64)?;
        let name_request = service
            .bus_name()
            .map(|name| bus.request_name(name, DO_NOT_QUEUE))
            .transpose()?;
        peers.push(Peer {
            bus,
            service,
            name_request,
        });
    }

    for peer in peers.iter_mut().filter(|peer| peer.name_request.is_none()) {
        peer.service.start(&mut peer.bus);
        log("ready", peer.service.label());
    }

    // The benchmark starts driving both UPower and login1 on a single "ready power".
    let mut power_ready = PowerReady::new(&peers);

    loop {
        for (token, peer) in peers.iter().enumerate() {
            poll.interest(peer.bus.as_fd(), token as u64, true, peer.bus.wants_write())?;
        }

        let token = poll.wait()? as usize;
        let peer = &mut peers[token];
        // The harness stops the buses before the fixtures: a closed bus is a normal exit.
        let read = peer.bus.flush().and_then(|()| peer.bus.poll_read());
        let messages = match read {
            Ok(messages) => messages,
            Err(error) if bus_closed(&error) => return Ok(()),
            Err(error) => return Err(error.into()),
        };

        for message in messages {
            if let Some(ready) = peer.claim(&message, &mut power_ready)? {
                if ready {
                    log("ready", peer.service.label());
                }
                continue;
            }

            peer.service.handle(&mut peer.bus, &message);
        }
    }
}

struct PowerReady(std::collections::HashSet<&'static str>);

impl Peer {
    // None is ordinary service traffic. A matching reply can start a peer
    // before every peer sharing its readiness label has started.
    fn claim(&mut self, message: &Message, power: &mut PowerReady) -> Result<Option<bool>, String> {
        if self.name_request.is_none() || message.reply_serial != self.name_request {
            return Ok(None);
        }

        if message.kind != Kind::Return
            || !matches!(message.body.as_slice(), [stilra_dbus::Value::U32(1 | 4)])
        {
            return Err(format!("could not claim {:?}", self.service.bus_name()));
        }

        self.name_request = None;
        self.service.start(&mut self.bus);
        if self.service.label() != "power" {
            return Ok(Some(true));
        }

        let name = self
            .service
            .bus_name()
            .expect("power service must claim a name");
        log("ready", name);
        Ok(Some(power.claimed(name)))
    }
}

impl PowerReady {
    fn new(peers: &[Peer]) -> Self {
        Self(
            peers
                .iter()
                .filter(|peer| peer.service.label() == "power")
                .filter_map(|peer| peer.service.bus_name())
                .collect(),
        )
    }

    fn claimed(&mut self, name: &str) -> bool {
        self.0.remove(name) && self.0.is_empty()
    }
}

#[test]
fn power_requires_each_distinct_name_in_either_order() {
    for [first, last] in [["battery", "login"], ["login", "battery"]] {
        let mut pending = PowerReady([first, last].into());
        assert!(!pending.claimed(first));
        assert!(!pending.claimed(first));
        assert!(pending.claimed(last));
        assert!(!pending.claimed(last));
    }

    assert!(PowerReady(["battery"].into()).claimed("battery"));
}
