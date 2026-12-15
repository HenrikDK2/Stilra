//! Real wm and wm-portal on a private D-Bus bus, with the stand-in portal frontend that opens
//! the screenshot picker (ports of picker_flow.picker_session, private_bus.py and
//! portal_overlay_flow.py).

use crate::client::{Pipes, Proc};
use crate::common::Result;
use crate::common::rx::re;
use crate::fixture_io::{Scratch, wait_match};
use crate::session::Session;
use std::fs::{self, File, OpenOptions};
use std::io::BufReader;
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};

const BUS_POLICY: &str = "<allow send_destination=\"*\" eavesdrop=\"true\"/>\n\
<allow eavesdrop=\"true\"/><allow own=\"*\"/>";
const FRONTEND_PIPES: Pipes = Pipes {
    stdin: true,
    stdout: true,
    stderr: false,
};

/// A private session bus daemon, killed on drop.
pub(crate) struct Bus {
    daemon: Child,
    // Held open for the daemon's life; it prints its address only once.
    _stdout: BufReader<ChildStdout>,
}

impl Bus {
    pub(crate) fn pid(&self) -> u32 {
        self.daemon.id()
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Start the daemon with the permissive policy; returns it with its address once it is ready.
pub(crate) fn private_bus(directory: &Path) -> Result<(Bus, String)> {
    let address = format!("unix:path={}", directory.join("bus").display());
    let config = directory.join("bus.conf");
    let text = format!(
        "<busconfig><type>session</type><listen>{}</listen><auth>EXTERNAL</auth>\
         <policy context=\"default\">{BUS_POLICY}</policy></busconfig>",
        escape(&address)
    );
    fs::write(&config, text).map_err(|e| e.to_string())?;
    let mut daemon = Command::new("dbus-daemon")
        .arg(format!("--config-file={}", config.display()))
        .args(["--nofork", "--print-address=1"])
        .arg(format!("--address={address}"))
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("dbus-daemon: {e}"))?;
    let stdout = daemon.stdout.take().ok_or("dbus-daemon stdout")?;
    let mut reader = BufReader::new(stdout);
    let ready = wait_match(&mut reader, re("^unix:"))?;

    Ok((
        Bus {
            daemon,
            _stdout: reader,
        },
        ready.trim().to_owned(),
    ))
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bus_address_characters_are_xml_escaped() {
        assert_eq!(escape("unix:path=/a&b<c>"), "unix:path=/a&amp;b&lt;c&gt;");
    }
}
