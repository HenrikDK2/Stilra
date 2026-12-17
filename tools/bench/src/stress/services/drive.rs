//! Slow update driver: the fixtures are passive, so a thread calls their test hooks with
//! `dbus-send` at the cadence of a real laptop session, not as a flood.

use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

const TICK: Duration = Duration::from_millis(500);
/// Ticks between calls: scan strengths, battery change, track change, play/pause.
const SCAN: u64 = 4;
const BATTERY: u64 = 10;
const TRACK: u64 = 12;
const PAUSE: u64 = 30;

/// One bus: `dbus-send --address` skips registration, so the bus is addressed by environment.
struct Bus {
    system: bool,
    address: String,
}

impl Bus {
    fn call(&self, destination: &str, path: &str, member: &str, args: &[String]) {
        let (flag, variable) = if self.system {
            ("--system", "DBUS_SYSTEM_BUS_ADDRESS")
        } else {
            ("--session", "DBUS_SESSION_BUS_ADDRESS")
        };
        let _ = Command::new("dbus-send")
            .env(variable, &self.address)
            .args([flag, "--print-reply", "--type=method_call"])
            .arg(format!("--dest={destination}"))
            .arg(path)
            .arg(member)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

fn battery(step: u64) -> Vec<String> {
    let percent = 72.0 - (step % 40) as f64 * 0.5;

    vec![
        "boolean:true".into(),
        "uint32:2".into(),
        format!("double:{percent}"),
        format!("int64:{}", (percent * 60.0) as i64),
        "int64:0".into(),
    ]
}

/// One driver call: the bus, destination, object path, member and arguments.
pub(in crate::stress) struct Update {
    pub system: bool,
    pub destination: &'static str,
    pub path: &'static str,
    pub member: String,
    pub args: Vec<String>,
}

/// The calls due at `tick` (one per `TICK`, starting at 1), in send order.
pub(in crate::stress) fn due(tick: u64) -> Vec<Update> {
    let nm = "org.freedesktop.NetworkManager";
    let (object, transport) = ("/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player");
    let player = "org.mpris.MediaPlayer2.PanelFixture";
    let mut calls = Vec::new();

    if tick.is_multiple_of(SCAN) {
        calls.push(Update {
            system: true,
            destination: nm,
            path: "/org/freedesktop/NetworkManager",
            member: format!("{nm}.StrengthNoise"),
            args: Vec::new(),
        });
    }
    if tick.is_multiple_of(BATTERY) {
        calls.push(Update {
            system: true,
            destination: "org.freedesktop.UPower",
            path: "/org/freedesktop/UPower",
            member: "org.stilra.Fixture.Power.Update".into(),
            args: battery(tick / BATTERY),
        });
    }
    for (every, name) in [(TRACK, "Next"), (PAUSE, "PlayPause")] {
        if tick.is_multiple_of(every) {
            calls.push(Update {
                system: false,
                destination: player,
                path: object,
                member: format!("{transport}.{name}"),
                args: Vec::new(),
            });
        }
    }

    calls
}

/// Milliseconds between driver ticks.
pub(in crate::stress) fn tick_ms() -> u64 {
    TICK.as_millis() as u64
}

pub(super) fn spawn(stop: Arc<AtomicBool>, system: &str, session: &str) -> JoinHandle<()> {
    let buses = [
        Bus {
            system: true,
            address: system.to_owned(),
        },
        Bus {
            system: false,
            address: session.to_owned(),
        },
    ];
    std::thread::spawn(move || {
        let mut tick = 1;

        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(TICK);

            for call in due(tick) {
                let bus = &buses[usize::from(!call.system)];
                bus.call(call.destination, call.path, &call.member, &call.args);
            }

            tick += 1;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_fall_on_their_ticks() {
        let members = |tick| -> Vec<String> { due(tick).into_iter().map(|c| c.member).collect() };
        assert!(members(1).is_empty());
        assert_eq!(members(SCAN).len(), 1);
        assert_eq!(members(BATTERY), ["org.stilra.Fixture.Power.Update"]);
        assert_eq!(due(BATTERY)[0].args.len(), 5);
        // Tick 12 is also a scan tick, so the track change comes last.
        assert!(members(TRACK).last().unwrap().ends_with(".Next"));
        // Tick 60 is a multiple of scan, battery, track and pause: all four, bus order fixed.
        assert_eq!(members(60).len(), 4);
    }
}
