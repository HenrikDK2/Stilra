//! A booted desktop in one sandbox: private buses, fakes, direct `stilra-session` boot on
//! lavapipe, compositor crash and session restart.
//!
//! The harness plays greetd's part after login: it starts `stilra-session` directly (no greeter)
//! and starts it again when the session ends, as greetd does after a session exits.

use crate::agent_client::{Agent, Event, Exit};
use crate::control::Control;
use crate::flags;
use crate::host::{self, CaseDir, Host};
use crate::sandbox::{self, Sandbox};
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use stilra_fakes::pulse::{Pulse, PulseConfig};

/// What a case sets up before boot.
pub struct Options {
    /// Case directory name under `.target/journey-boot`.
    pub name: String,
    /// Shared config (`~/.config/stilra/config`).
    pub config: String,
    /// Desktop entries copied from the repository into `~/.local/share/applications`.
    pub desktop_entries: Vec<PathBuf>,
    /// Extra environment for every case process.
    pub env: Vec<(&'static str, String)>,
}

/// Wall time of the boot phases.
#[derive(Default, Debug, Clone, Copy)]
pub struct Timings {
    pub sandbox: Duration,
    pub buses: Duration,
    pub session: Duration,
}

pub struct Desktop {
    pub dir: CaseDir,
    host: Host,
    sandbox: Option<Sandbox>,
    agent: Option<Agent>,
    _pulse: Option<Pulse>,
    control: Option<Control>,
    sessions: u32,
    pub timings: Timings,
}

const BUS_CONFIG: &str = "<busconfig><type>TYPE</type><listen>unix:path=PATH</listen>\
<auth>EXTERNAL</auth><policy context=\"default\"><allow send_destination=\"*\"/>\
<allow receive_sender=\"*\"/><allow own=\"*\"/></policy></busconfig>";

/// `systemctl` and `dbus-update-activation-environment` record their calls instead of reaching
/// a user manager the sandbox does not have (as the Python harness's shims do).
/// Size of the virtual clock page (stilra-sys vclock PAGE_SIZE).
const CLOCK_PAGE_SIZE: usize = 8192;
const SHIM: &str = "#!/bin/sh\nprintf '%s %s\\n' \"${0##*/}\" \"$*\" >> \"$HOME/activation\"\n";

impl Desktop {
    /// Sandbox, buses and fakes; no session yet ([`Self::start_session`]).
    pub fn prepare(host: &Host, options: &Options) -> io::Result<Self> {
        let dir = CaseDir::create(&host.repo, &options.name)?;
        let runtime = flags::runtime_dir(host.uid);
        fs::write(dir.home.join("config/stilra/config"), &options.config)?;

        for entry in &options.desktop_entries {
            let name = entry
                .file_name()
                .ok_or_else(|| io::Error::other("entry without name"))?;
            fs::copy(
                host.repo.join(entry),
                dir.home.join("data/applications").join(name),
            )?;
        }

        for name in ["systemctl", "dbus-update-activation-environment"] {
            dir.shim(name, SHIM)?;
        }

        for (kind, socket) in [("session", "bus"), ("system", "system-bus")] {
            let config = BUS_CONFIG
                .replace("TYPE", kind)
                .replace("PATH", &format!("{runtime}/{socket}"));
            fs::write(dir.runtime.join(format!("{kind}.conf")), config)?;
        }

        let mut extra = crate::session_env::session_env(host, &runtime);
        extra.extend(options.env.iter().cloned());
        let env = sandbox::environment(host, &extra);
        let sandbox = Sandbox::start(host, &dir, &env)?;
        let mut timings = Timings {
            sandbox: sandbox.startup,
            ..Timings::default()
        };

        let mut agent = Agent::connect(&dir.runtime.join("agent.sock"))?;

        let buses = Instant::now();

        for kind in ["session", "system"] {
            let config = format!("--config-file={runtime}/{kind}.conf");
            let name = format!("{kind}-bus");
            agent.spawn(
                &name,
                &[],
                &["dbus-daemon", &config, "--nofork", "--print-address"],
            )?;
            // The address is printed once the daemon listens.
            agent.first_line(&name, Duration::from_secs(5))?;
        }

        timings.buses = buses.elapsed();
        // Fakes run in the harness and serve sockets inside the case's runtime directory.
        let pulse = Pulse::start(
            &dir.runtime.join("pulse"),
            PulseConfig::from_env(false, false, false),
            false,
        )
        .map_err(|error| io::Error::other(format!("pulse fake: {error}")))?;

        Ok(Self {
            dir,
            host: host.clone(),
            sandbox: Some(sandbox),
            agent: Some(agent),
            _pulse: Some(pulse),
            control: None,
            sessions: 0,
            timings,
        })
    }

    fn agent(&mut self) -> &mut Agent {
        self.agent.as_mut().expect("agent lives until teardown")
    }

    /// Agent name of the current session (`session-N`).
    pub fn session_name(&self) -> String {
        format!("session-{}", self.sessions)
    }

    /// Start `stilra-session` with a fresh control secret and connect the control client.
    pub fn start_session(&mut self) -> io::Result<()> {
        let started = Instant::now();
        self.sessions += 1;
        let name = self.session_name();
        let secret = host::secret()?;
        let secret_file = self.dir.runtime.join("control-secret");
        fs::write(&secret_file, &secret)?;
        fs::set_permissions(&secret_file, fs::Permissions::from_mode(0o600))?;
        let inside = format!("{}/control-secret", flags::runtime_dir(self.host.uid));
        let clock = self.clock_page()?;
        let agent = self.agent();
        agent.spawn(
            &name,
            &[
                ("STILRA_TEST_CONTROL_SECRET", &inside),
                ("STILRA_VCLOCK", &clock),
            ],
            &["stilra-session"],
        )?;
        let display = agent.first_line(&name, Duration::from_secs(20))?;

        if !display.starts_with("wayland-stilra-") {
            return Err(io::Error::other(format!(
                "session printed {display:?}, not a display"
            )));
        }

        let control = Control::connect(
            &self.dir.runtime.join(&display),
            &secret,
            Duration::from_secs(5),
        )?;

        if secret_file.exists() {
            return Err(io::Error::other(
                "compositor left the control secret file in place",
            ));
        }

        self.control = Some(control);
        self.timings.session = started.elapsed();

        Ok(())
    }

    /// Run `argv` in the sandbox as `name`; its stdout lines. Fails on a non-zero exit.
    pub fn run_command(&mut self, name: &str, argv: &[&str]) -> io::Result<String> {
        let runtime = flags::runtime_dir(self.host.uid);
        let display = fs::read_dir(&self.dir.runtime)?
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .find(|name| name.starts_with("wayland-stilra-") && !name.contains('.'))
            .ok_or_else(|| io::Error::other("no session display to run a command against"))?;
        let agent = self.agent();
        agent.spawn(
            name,
            &[("WAYLAND_DISPLAY", &display), ("XDG_RUNTIME_DIR", &runtime)],
            argv,
        )?;
        let mut out = String::new();

        loop {
            let event = agent.wait(Duration::from_secs(60), |event| {
                event.name() == name && !matches!(event, Event::Spawned { .. })
            })?;

            match event {
                Event::Line { text, .. } => {
                    out.push_str(&text);
                    out.push('\n');
                }
                Event::Exited { code: 0, .. } => return Ok(out),
                Event::Exited { code, .. } => {
                    return Err(io::Error::other(format!("{name} exited {code}: {out}")));
                }
                other => return Err(io::Error::other(format!("{name} {argv:?}: {other:?}"))),
            }
        }
    }

    pub fn control(&mut self) -> &mut Control {
        self.control.as_mut().expect("a session is running")
    }

    /// Start the greeter as greetd does (`wm --greeter stilra-greeter`, headless, 800x600) with
    /// `env` added. A greeter compositor listens on no socket, so no control client: input goes
    /// through the `WM_TEST_EVDEV` fixture devices.
    pub fn start_greeter(&mut self, env: &[(&str, &str)]) -> io::Result<()> {
        let clock = self.clock_page()?;
        let greeter = format!("{}/stilra-greeter", flags::BIN);
        let mut vars = vec![("STILRA_VCLOCK", clock.as_str())];
        vars.extend_from_slice(env);
        let agent = self.agent();
        agent.spawn(
            "greeter",
            &vars,
            &[
                "wm",
                "--backend",
                "headless",
                "--socket",
                "journey-greeter",
                "--size",
                "800x600",
                "--renderer",
                "vulkan",
                "--greeter",
                &greeter,
            ],
        )?;
        let display = agent.first_line("greeter", Duration::from_secs(20))?;

        if display != "journey-greeter" {
            return Err(io::Error::other(format!(
                "greeter compositor printed {display:?}, not its name"
            )));
        }

        Ok(())
    }

    /// Wait until process `name` (or a descendant sharing its stdout) prints the line `text`.
    /// `drawn`: a lock client (lock screen, greeter) painted its first frame.
    pub fn wait_line(&mut self, name: &str, text: &str, timeout: Duration) -> io::Result<()> {
        self.agent()
            .wait(timeout, |event| {
                matches!(
                    event,
                    Event::Line { name: from, text: line } if from == name && line == text
                )
            })
            .map(drop)
            .map_err(|error| {
                let what = format!("{name} never printed {text:?}: {error}");
                io::Error::new(error.kind(), what)
            })
    }

    /// Wait for the greeter compositor to exit (after `start_session`, greetd runs the session).
    pub fn greeter_exit(&mut self, timeout: Duration) -> io::Result<Exit> {
        self.agent().exit("greeter", timeout)
    }

    /// Host pids of the sandbox processes named `comm`.
    pub fn processes(&self, comm: &str) -> Vec<u32> {
        self.sandbox
            .as_ref()
            .map_or_else(Vec::new, |sandbox| sandbox.find(comm))
    }

    /// Kill the compositor with `signal` (a crash) and wait for the session to end.
    pub fn crash_compositor(&mut self, signal: &str) -> io::Result<Exit> {
        let name = self.session_name();
        self.control = None;
        let killed = self.agent().kill(signal, "wm")?;

        if killed != 1 {
            return Err(io::Error::other(format!(
                "{killed} compositors signalled, expected 1"
            )));
        }

        self.agent().exit(&name, Duration::from_secs(10))
    }

    /// The session's virtual clock page (layout in libs/platform/sys/src/vclock.rs), shared by
    /// every process of the session and kept across a compositor restart: virtual time only
    /// grows. Its path inside the sandbox.
    fn clock_page(&self) -> io::Result<String> {
        let page = self.dir.runtime.join("vclock");

        if !page.exists() {
            let mut bytes = vec![0u8; CLOCK_PAGE_SIZE];
            bytes[..4].copy_from_slice(&u32::from_be_bytes(*b"VCLK").to_ne_bytes());
            fs::write(&page, bytes)?;
        }

        Ok(format!("{}/vclock", flags::runtime_dir(self.host.uid)))
    }

    /// The virtual clock page's offset in ns: total virtual time skipped (byte 8, native u64).
    pub fn clock_offset(&self) -> io::Result<u64> {
        let page = fs::read(self.dir.runtime.join("vclock"))?;
        let bytes = page
            .get(8..16)
            .and_then(|slice| <[u8; 8]>::try_from(slice).ok())
            .ok_or_else(|| io::Error::other("short clock page"))?;

        Ok(u64::from_ne_bytes(bytes))
    }

    /// The tail of a log under the case's log directory or the session's stilra logs.
    pub fn log_tail(&self, relative: &str, bytes: usize) -> String {
        let candidates = [
            self.dir.logs.join(relative),
            self.dir.home.join("state/stilra/logs").join(relative),
        ];
        let text = candidates
            .iter()
            .find_map(|path| fs::read_to_string(path).ok())
            .unwrap_or_default();
        let start = text.len().saturating_sub(bytes);
        let start = (start..text.len())
            .find(|index| text.is_char_boundary(*index))
            .unwrap_or(text.len());

        text[start..].to_owned()
    }

    /// End the sandbox; return the pids that outlived it (the pilot requires none).
    pub fn teardown(mut self) -> io::Result<Vec<u32>> {
        self.control = None;
        self.agent = None;
        let leftovers = self
            .sandbox
            .take()
            .map_or_else(|| Ok(Vec::new()), Sandbox::teardown)?;
        self._pulse = None;

        Ok(leftovers)
    }
}

impl Drop for Desktop {
    /// A failed case still ends its sandbox; [`Desktop::teardown`] is the checked path.
    fn drop(&mut self) {
        self.control = None;
        self.agent = None;

        if let Some(sandbox) = self.sandbox.take() {
            let _ = sandbox.teardown();
        }
    }
}
