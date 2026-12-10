//! Desktop helpers for clients started by name (the RAM bench): spawn against the session display,
//! signal, wait for the session, read the sandbox namespace.

use super::Desktop;
use crate::agent_client::Exit;
use crate::flags;
use crate::sandbox::Sandbox;
use std::fs;
use std::io;
use std::time::Duration;

impl Desktop {
    /// Start `argv` in the sandbox as `name` against the session display; do not wait for it.
    /// `env` is added to the display variables.
    pub fn spawn_client(
        &mut self,
        name: &str,
        env: &[(&str, &str)],
        argv: &[&str],
    ) -> io::Result<u32> {
        let runtime = flags::runtime_dir(self.host.uid);
        let display = fs::read_dir(&self.dir.runtime)?
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .find(|name| name.starts_with("wayland-stilra-") && !name.contains('.'))
            .ok_or_else(|| io::Error::other("no session display to run a command against"))?;
        let mut vars = vec![
            ("WAYLAND_DISPLAY", display.as_str()),
            ("XDG_RUNTIME_DIR", runtime.as_str()),
        ];
        vars.extend_from_slice(env);

        self.agent().spawn(name, &vars, argv)
    }

    /// Wait for the current session to end (the log-out of a desktop run).
    pub fn session_exit(&mut self, timeout: Duration) -> io::Result<Exit> {
        let name = self.session_name();
        self.control = None;

        self.agent().exit(&name, timeout)
    }

    /// Signal every sandbox process named `comm`; how many were signalled.
    pub fn signal(&mut self, signal: &str, comm: &str) -> io::Result<usize> {
        self.agent().kill(signal, comm)
    }

    /// Inode of the sandbox's pid namespace; `sandbox::processes_in` lists its processes.
    pub fn namespace(&self) -> u64 {
        self.sandbox.as_ref().map_or(0, Sandbox::namespace)
    }

    /// First stdout line of case process `name`.
    pub fn first_line(&mut self, name: &str, timeout: Duration) -> io::Result<String> {
        self.agent().first_line(name, timeout)
    }
}
