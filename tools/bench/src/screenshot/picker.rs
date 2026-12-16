//! Real wm and wm-portal on a private D-Bus bus, with the stand-in portal frontend that opens
//! the screenshot picker (ports of picker_flow.picker_session, private_bus.py and
//! portal_overlay_flow.py).

use crate::client::{Pipes, Proc};
use crate::common::Result;
use crate::common::rx::re;
use crate::fixture_io::{Scratch, wait_match};
use crate::private_bus::{Bus, private_bus};
use crate::session::Session;
use std::fs::{File, OpenOptions};
use std::io::BufReader;
use std::path::Path;
use std::process::Command;

const FRONTEND_PIPES: Pipes = Pipes {
    stdin: true,
    stdout: true,
    stderr: false,
};

/// A headless wm that spawns the real wm-portal on a private bus.
///
/// The portal's protocol debug goes to its own FIFO (`log`): sharing wm's stderr interleaves the
/// two writers mid-line and corrupts matches.
pub struct PickerSession {
    frontend: Option<Proc>,
    pub session: Session,
    log: BufReader<File>,
    bin: std::path::PathBuf,
    _bus: Bus,
    _scratch: (Scratch, Scratch),
}

/// Start wm with the portal; `env` overrides (a `None` value unsets).
pub fn picker_session(
    bin: &Path,
    size: (usize, usize),
    renderer: Option<&str>,
    env: &[(&str, Option<&str>)],
) -> Result<PickerSession> {
    let io = |e: std::io::Error| e.to_string();
    let bus_directory = Scratch::new("wm-bus-").map_err(io)?;
    let log_directory = Scratch::new("wm-portal-log-").map_err(io)?;
    let (bus, address) = private_bus(bus_directory.path())?;
    let fifo = log_directory.path().join("log");
    let status = Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .map_err(|e| e.to_string())?;

    if !status.success() {
        return Err("mkfifo failed".into());
    }

    // Read-write open never blocks; the portal's redirect then finds a reader.
    let log = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&fifo)
        .map_err(io)?;
    let mut log = BufReader::new(log);
    let portal = bin.join("wm-portal");
    let command = format!(
        "sh -c \"WAYLAND_DEBUG=1 exec {} 2>{}\"",
        portal.display(),
        fifo.display()
    );
    let mut vars: Vec<(&str, Option<&str>)> = vec![
        ("WM_PORTAL", Some(&command)),
        ("DBUS_SESSION_BUS_ADDRESS", Some(&address)),
        ("WAYLAND_DEBUG", Some("server")),
        ("WM_TEST_TIME_SCALE", Some("100")),
    ];
    vars.extend_from_slice(env);
    let geometry = format!("{}x{}", size.0, size.1);
    let mut extra = Vec::new();

    if let Some(renderer) = renderer {
        extra.extend(["--renderer", renderer]);
    }

    extra.extend(["--size", &geometry, "--outputs", "1"]);
    let font = crate::common::repo::root().join("libs/toolkit/font/tests/fixtures/NotoSans.ttf");
    let config = format!(
        "panel {{\n    font = {f}\n    mono = {f}\n}}\n",
        f = font.display()
    );
    let session = Session::start_env(bin, &extra, &vars, Some(&config))?;

    // Requests need a portal that owns its bus name.
    wait_match(&mut log, re(r"-> wm_share_v1@\d+\.ready"))?;

    Ok(PickerSession {
        frontend: None,
        session,
        log,
        bin: bin.to_owned(),
        _bus: bus,
        _scratch: (bus_directory, log_directory),
    })
}

impl PickerSession {
    /// Block until a regex matches a portal log line.
    pub fn wait_log(&mut self, pattern: &'static str) -> Result<String> {
        wait_match(&mut self.log, re(pattern))
    }

    /// Block until wm consumed the overlay's latest buffer.
    pub fn released(&mut self) -> Result<()> {
        self.wait_log(r"<- wl_buffer@\d+\.release").map(drop)
    }

    /// Ask the real portal to open its screenshot picker and wait for its first frame.
    pub fn open_screenshot_picker(&mut self) -> Result<()> {
        if self.frontend.is_none() {
            let path = self.bin.join("examples/portal-frontend");
            let mut frontend = self
                .session
                .spawn(&path, &[] as &[&str], &[], FRONTEND_PIPES)?;
            wait_match(
                frontend.stdout.as_mut().ok_or("frontend stdout")?,
                re("ready"),
            )?;
            self.frontend = Some(frontend);
        }

        self.frontend
            .as_mut()
            .ok_or("frontend")?
            .send("screenshot\n")?;

        self.released()
    }
}
