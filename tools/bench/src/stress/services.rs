//! Opt-in workloads on private buses, started before the compositor so the panel finds them:
//! `--panel-services` (`panel-fixtures` plus a slow update driver), `--zerotier` (a fake systemd
//! unit and CLI stand-ins) and `--notify-burst` (the notifications daemon and a burst sender).
//! Without a flag the buses stay absent and the panel's service paths stay idle.

mod drive;
mod notify;
mod zerotier;

use crate::client::{Pipes, Proc};
use crate::common::Result;
use crate::fixture_io::Scratch;
use crate::private_bus::{Bus, private_bus};
use crate::session::Session;
use std::io::BufRead;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Power fixtures print the same label, so probe their separate bus names.
const READY: [&str; 3] = ["nm", "bluez", "mpris"];
const POWER_SERVICES: [&str; 2] = ["org.freedesktop.UPower", "org.freedesktop.login1"];
const READY_TIMEOUT: Duration = Duration::from_secs(15);
const PIPED: Pipes = Pipes {
    stdin: false,
    stdout: true,
    stderr: false,
};
const QUIET: Pipes = Pipes {
    stdin: false,
    stdout: false,
    stderr: false,
};

fn pending_power(mut owns: impl FnMut(&str) -> Result<bool>) -> Result<Vec<&'static str>> {
    let mut pending = Vec::new();
    for service in POWER_SERVICES {
        if !owns(service)? {
            pending.push(service);
        }
    }
    Ok(pending)
}

fn wait_power(system: &str, deadline: Instant) -> Result<()> {
    loop {
        let pending = pending_power(|name| super::dbus::owns(system, name))?;
        if pending.is_empty() {
            return Ok(());
        }

        if Instant::now() >= deadline {
            return Err(format!(
                "panel-fixtures not ready: still waiting for {pending:?}"
            ));
        }

        std::thread::sleep(Duration::from_millis(50));
    }
}

pub(in crate::stress) struct Services {
    _scratch: Scratch,
    buses: [(Bus, String); 2],
    backlight: String,
    zerotier: Option<String>,
    flags: [bool; 3],
    procs: Vec<(&'static str, Proc)>,
    drivers: Vec<(Arc<AtomicBool>, JoinHandle<Result<()>>)>,
    notifier: Option<(Arc<AtomicBool>, JoinHandle<()>)>,
}

impl Services {
    /// Start both buses before the compositor so the panel finds them at launch.
    pub(in crate::stress) fn buses(options: &super::Options) -> Result<Self> {
        let scratch = Scratch::new("stress-bus-").map_err(|e| e.to_string())?;
        let start = |name: &str| -> Result<(Bus, String)> {
            let directory = scratch.path().join(name);
            std::fs::create_dir(&directory).map_err(|e| format!("{}: {e}", directory.display()))?;
            let (bus, _) = private_bus(&directory)?;
            Ok((
                bus,
                format!("unix:path={}", directory.join("bus").display()),
            ))
        };
        let buses = [start("system")?, start("session")?];
        let backlight = scratch.path().join("backlight").display().to_string();

        let zerotier = if options.workloads.zerotier {
            let directory = scratch.path().join("zerotier");
            zerotier::prepare(&directory).map_err(|e| format!("zerotier fixture: {e}"))?;
            Some(directory.display().to_string())
        } else {
            None
        };

        Ok(Self {
            _scratch: scratch,
            buses,
            backlight,
            zerotier,
            flags: [
                options.workloads.panel_services,
                options.workloads.zerotier,
                options.workloads.notify_burst,
            ],
            procs: Vec::new(),
            drivers: Vec::new(),
            notifier: None,
        })
    }

    /// Overrides of the session environment that point the panel at these buses.
    pub(in crate::stress) fn env(&self) -> Vec<(&'static str, String)> {
        let mut env = vec![
            ("DBUS_SYSTEM_BUS_ADDRESS", self.buses[0].1.clone()),
            ("DBUS_SESSION_BUS_ADDRESS", self.buses[1].1.clone()),
            ("WM_PANEL_BACKLIGHT_ROOT", self.backlight.clone()),
        ];
        env.extend(
            self.zerotier
                .iter()
                .map(|directory| ("WM_TEST_PANEL_ZEROTIER", directory.clone())),
        );

        env
    }

    /// Start every requested workload and wait until its processes answer.
    pub(in crate::stress) fn start(&mut self, session: &mut Session, bin: &Path) -> Result<()> {
        let [panel, zerotier, notify] = self.flags;
        let (system, user) = (self.buses[0].1.clone(), self.buses[1].1.clone());

        if panel {
            self.fixtures(session, bin, &system, &user)?;
        }
        if zerotier {
            let directory = self.zerotier.clone().ok_or("zerotier directory")?;
            let program = bin.join("stilra-fakes");
            let mut proc = session.spawn(&program, &["zerotier", &directory], &[], PIPED)?;
            proc.wait_stdout("ready")?;
            self.procs.push(("zerotier-fake", proc));
        }
        if notify {
            let proc = session.spawn(&bin.join("stilra-notify"), &[] as &[&str], &[], QUIET)?;
            super::dbus::wait_owner(&user)?;
            self.procs.push(("notifications", proc));
            let stop = Arc::new(AtomicBool::new(false));
            self.notifier = Some((stop.clone(), notify::spawn(stop, user.clone())));
        }

        Ok(())
    }

    /// End the notification bursts and close what they left, urgent toasts included. The caller
    /// does this before the no-input phases so they measure a daemon with nothing to show.
    pub(in crate::stress) fn quiet_notifications(&mut self) {
        if let Some((stop, thread)) = self.notifier.take() {
            stop.store(true, Ordering::Relaxed);
            let _ = thread.join();
        }
    }

    /// Serve the panel fixtures, wait until each answers, then start the update driver.
    fn fixtures(
        &mut self,
        session: &mut Session,
        bin: &Path,
        system: &str,
        user: &str,
    ) -> Result<()> {
        let program = bin.join("examples/panel-fixtures");
        let mut proc = session.spawn(&program, &["nm", "bluez", "mpris", "power"], &[], PIPED)?;
        let stdout = proc.stdout.take().ok_or("panel-fixtures stdout")?;
        let (sender, lines) = mpsc::channel();
        // Keep draining after startup: the fixtures log every command the panel causes.
        std::thread::spawn(move || {
            for line in stdout.lines().map_while(std::result::Result::ok) {
                let _ = sender.send(line);
            }
        });
        let mut pending = READY.to_vec();
        let deadline = Instant::now() + READY_TIMEOUT;

        while !pending.is_empty() {
            let line = lines
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| format!("panel-fixtures not ready: still waiting for {pending:?}"))?;

            if let Some(name) = line.strip_prefix("ready ") {
                pending.retain(|label| *label != name);
            }
        }

        wait_power(system, deadline)?;
        let stop = Arc::new(AtomicBool::new(false));
        self.drivers
            .push((stop.clone(), drive::spawn(stop, system, user)));
        self.procs.push(("panel-fixtures", proc));

        Ok(())
    }

    /// Processes whose CPU and wakeups the phase table reports beside the panel.
    pub(in crate::stress) fn peers(&self) -> Vec<(&'static str, u32)> {
        let mut peers: Vec<_> = self
            .buses
            .iter()
            .zip(["system bus", "session bus"])
            .map(|((bus, _), name)| (name, bus.pid()))
            .collect();
        peers.extend(self.procs.iter().map(|(name, proc)| (*name, proc.pid)));

        peers
    }
}

impl Services {
    pub(super) fn finish_drivers(&mut self) -> Result<()> {
        for (stop, _) in &self.drivers {
            stop.store(true, Ordering::Relaxed);
        }

        let mut errors = Vec::new();
        for (_, thread) in self.drivers.drain(..) {
            if let Err(error) = thread
                .join()
                .unwrap_or_else(|_| Err("panel update driver panicked".into()))
            {
                errors.push(error);
            }
        }

        errors
            .is_empty()
            .then_some(())
            .ok_or_else(|| errors.join("\n"))
    }
}

impl Drop for Services {
    fn drop(&mut self) {
        self.quiet_notifications();
        if let Err(error) = self.finish_drivers() {
            eprintln!("panel updates: {error}");
        }
    }
}

pub(super) fn panel_tick_ms() -> u64 {
    drive::tick_ms()
}

/// The panel driver's calls over the first `ms` of a run, as `panel` fixture records.
pub(super) fn panel_records(ms: u64) -> Vec<stilra_fixtures::Record> {
    let tick = drive::tick_ms();
    (1..=ms / tick)
        .flat_map(|n| {
            drive::due(n).into_iter().map(move |call| {
                let mut fields = vec![call.destination.to_owned(), call.member];
                fields.extend(call.args);
                stilra_fixtures::Record {
                    at_ms: n * tick,
                    kind: "update".into(),
                    fields,
                }
            })
        })
        .collect()
}

/// Start the session, with the service buses already listening when asked for.
pub(super) fn session(
    options: &super::Options,
    env: &[(&str, &str)],
    config: &str,
) -> Result<(Session, Option<Services>)> {
    let services = options
        .workloads
        .any()
        .then(|| Services::buses(options))
        .transpose()?;
    let mut buses: Vec<_> = services.iter().flat_map(Services::env).collect();
    let mut args = vec!["--size", &options.size];
    if let Some(display) = &options.display {
        buses.extend(display.env());
        args.extend(super::sim_display::ARGS);
    }
    let mut env = env.to_vec();
    env.extend(buses.iter().map(|(name, value)| (*name, value.as_str())));
    let session = Session::start(&options.bin, &args, &env, Some(config))?;

    Ok((session, services))
}

/// Panel, then bus and fixture processes, whose use each phase reports beside the compositor.
pub(super) fn peers(
    wm: u32,
    services: Option<&mut Services>,
    session: &mut Session,
    bin: &Path,
) -> Result<super::peers::Peers> {
    let mut peers: super::peers::Peers = super::peers::child(wm, "stilra-panel")
        .map(|pid| ("panel", pid))
        .into_iter()
        .collect();

    if let Some(services) = services {
        services.start(session, bin)?;
        peers.extend(services.peers());
    }

    Ok(peers)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_power_service_must_be_ready_independently() {
        for missing in POWER_SERVICES {
            let pending = pending_power(|name| Ok(name != missing)).unwrap();
            assert_eq!(pending, [missing]);
        }

        assert!(pending_power(|_| Ok(true)).unwrap().is_empty());
    }
}
