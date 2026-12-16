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

pub(super) fn spawn(stop: Arc<AtomicBool>, system: &str, session: &str) -> JoinHandle<()> {
    let system = Bus {
        system: true,
        address: system.to_owned(),
    };
    let session = Bus {
        system: false,
        address: session.to_owned(),
    };
    std::thread::spawn(move || {
        let nm = "org.freedesktop.NetworkManager";
        let player = "org.mpris.MediaPlayer2.PanelFixture";
        let (object, transport) = ("/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player");
        let mut tick = 1;

        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(TICK);

            if tick % SCAN == 0 {
                system.call(
                    nm,
                    "/org/freedesktop/NetworkManager",
                    &format!("{nm}.StrengthNoise"),
                    &[],
                );
            }

            if tick % BATTERY == 0 {
                let member = "org.stilra.Fixture.Power.Update";
                let args = battery(tick / BATTERY);
                system.call(
                    "org.freedesktop.UPower",
                    "/org/freedesktop/UPower",
                    member,
                    &args,
                );
            }

            if tick % TRACK == 0 {
                session.call(player, object, &format!("{transport}.Next"), &[]);
            }

            if tick % PAUSE == 0 {
                session.call(player, object, &format!("{transport}.PlayPause"), &[]);
            }

            tick += 1;
        }
    })
}
