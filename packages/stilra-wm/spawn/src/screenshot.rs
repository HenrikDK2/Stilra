use std::{ffi::OsString, io, os::unix::net::UnixStream, path::PathBuf};

use stilra_desktop_launch::{executable, is_executable};
use stilra_sys::{inherit::descriptor, peercred::PeerProcess};

use super::Programs;

pub(super) struct Screenshot {
    binary: Option<PathBuf>,
    request: Option<bool>,
    writers: Vec<(u32, PeerProcess)>,
}

impl Screenshot {
    pub(super) fn new() -> Self {
        let binary = std::env::current_exe()
            .ok()
            .map(|path| path.with_file_name("stilra-screenshot"))
            .filter(|path| is_executable(path))
            .or_else(|| executable("stilra-screenshot"));
        Self {
            binary,
            request: None,
            writers: Vec::new(),
        }
    }
}

impl Programs {
    /// The copy thread opens a separate client while the managed child is alive.
    pub fn png_writer(&self, pid: u32) -> bool {
        self.portal.pid() == Some(pid)
            || self
                .screenshot
                .writers
                .iter()
                .any(|(child, process)| *child == pid && process.is_alive())
    }

    pub fn request_screenshot(&mut self, full: bool) {
        if self.screenshot.binary.is_some() {
            self.screenshot.request = Some(full);
        }
    }

    /// Whether a screenshot launch is waiting for the next `before_draw` pass.
    pub fn has_screenshot_request(&self) -> bool {
        self.screenshot.request.is_some()
    }

    /// The pending screenshot request, `Some(full)` once per `request_screenshot`.
    pub fn take_screenshot_request(&mut self) -> Option<bool> {
        self.screenshot.request.take()
    }

    /// Start the screenshot tool with `args`, `client` as its Wayland connection.
    ///
    /// Fails without the tool, for which `take_screenshot_request` never returns a request.
    pub fn spawn_screenshot(&mut self, args: Vec<OsString>, client: UnixStream) -> io::Result<()> {
        let binary = self
            .screenshot
            .binary
            .as_ref()
            .ok_or(io::ErrorKind::NotFound)?;
        let mut launch = self.session_command(binary.as_os_str(), args, &self.socket);
        let fd = descriptor(launch.command_mut(), client)?;
        launch.command_mut().env("WAYLAND_SOCKET", fd.to_string());
        let pid = self.children.spawn(&mut launch)?;
        let writers = &mut self.screenshot.writers;
        writers.retain(|(_, process)| process.is_alive());
        if let Ok(process) = PeerProcess::from_pid(pid) {
            writers.push((pid, process));
        }

        Ok(())
    }
}
