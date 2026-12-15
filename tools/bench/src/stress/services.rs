//! `--panel-services`: the panel's quick-settings, MPRIS and battery services served by
//! `panel-fixtures` on private buses, with a slow driver that makes them publish updates.
//! Without the flag the session buses stay absent and the panel's service paths stay idle.

mod drive;

use crate::client::{Pipes, Proc};
use crate::common::Result;
use crate::fixture_io::Scratch;
use crate::screenshot::picker::{Bus, private_bus};
use crate::session::Session;
use std::io::BufRead;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Every fixture labels itself once; the `power` label covers both UPower and logind.
const READY: [&str; 4] = ["nm", "bluez", "mpris", "power"];
const READY_TIMEOUT: Duration = Duration::from_secs(15);

pub(in crate::stress) struct Services {
    _scratch: Scratch,
    buses: [(Bus, String); 2],
    backlight: String,
    fixtures: Option<Proc>,
    driver: Option<(Arc<AtomicBool>, JoinHandle<()>)>,
}

impl Services {
    /// Start both buses before the compositor so the panel finds them at launch.
    pub(in crate::stress) fn buses() -> Result<Self> {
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

        Ok(Self {
            _scratch: scratch,
            buses,
            backlight,
            fixtures: None,
            driver: None,
        })
    }

    /// Overrides of the session environment that point the panel at these buses.
    pub(in crate::stress) fn env(&self) -> [(&'static str, String); 3] {
        [
            ("DBUS_SYSTEM_BUS_ADDRESS", self.buses[0].1.clone()),
            ("DBUS_SESSION_BUS_ADDRESS", self.buses[1].1.clone()),
            ("WM_PANEL_BACKLIGHT_ROOT", self.backlight.clone()),
        ]
    }

    /// Serve the fixtures, wait until each answers, then start the update driver.
    pub(in crate::stress) fn start(&mut self, session: &mut Session, bin: &Path) -> Result<()> {
        let program = bin.join("examples/panel-fixtures");
        let mut proc = session.spawn(
            &program,
            &["nm", "bluez", "mpris", "power"],
            &[],
            Pipes {
                stdin: false,
                stdout: true,
                stderr: false,
            },
        )?;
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

        let stop = Arc::new(AtomicBool::new(false));
        let thread = drive::spawn(stop.clone(), &self.buses[0].1, &self.buses[1].1);
        self.driver = Some((stop, thread));
        self.fixtures = Some(proc);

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
        peers.extend(
            self.fixtures
                .iter()
                .map(|proc| ("panel-fixtures", proc.pid)),
        );

        peers
    }
}

impl Drop for Services {
    fn drop(&mut self) {
        if let Some((stop, thread)) = self.driver.take() {
            stop.store(true, Ordering::Relaxed);
            let _ = thread.join();
        }
    }
}

/// Start the session, with the service buses already listening when asked for.
pub(super) fn session(
    options: &super::Options,
    env: &[(&str, &str)],
    config: &str,
) -> Result<(Session, Option<Services>)> {
    let services = options.panel_services.then(Services::buses).transpose()?;
    let buses: Vec<_> = services.iter().flat_map(Services::env).collect();
    let mut env = env.to_vec();
    env.extend(buses.iter().map(|(name, value)| (*name, value.as_str())));
    let session = Session::start(&options.bin, &["--size", &options.size], &env, Some(config))?;

    Ok((session, services))
}

/// Panel, then bus and fixture processes, whose use each phase reports beside the compositor.
pub(super) fn peers(
    wm: u32,
    services: Option<&mut Services>,
    session: &mut Session,
    bin: &Path,
) -> Result<super::peers::Peers> {
    let mut peers: super::peers::Peers = super::peers::child(wm, "panel")
        .map(|pid| ("panel", pid))
        .into_iter()
        .collect();

    if let Some(services) = services {
        services.start(session, bin)?;
        peers.extend(services.peers());
    }

    Ok(peers)
}
