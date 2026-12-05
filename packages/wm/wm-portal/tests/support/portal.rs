//! Real `wm-portal` processes. Exit is seen as EOF on the stderr pipe, then
//! reaped; dropping a running process kills and reaps it.
use super::{
    PORTAL_NAME, PeerId,
    flow::{CHILD_TOKEN, Flow},
};

use std::{
    io::Read,
    os::fd::AsFd,
    process::{Child, ChildStderr, Command, ExitStatus, Stdio},
};

#[derive(Clone, Copy, Debug)]
pub struct ChildId(usize);

pub(super) struct Portal {
    process: Child,
    /// `None` after EOF.
    stderr: Option<ChildStderr>,
    output: Vec<u8>,
    status: Option<ExitStatus>,
}

impl Portal {
    pub(super) fn log(&self) -> String {
        String::from_utf8_lossy(&self.output).into_owned()
    }
}

impl Drop for Portal {
    fn drop(&mut self) {
        if self.status.is_none() {
            let _ = self.process.kill();
            let _ = self.process.wait();
        }
    }
}

impl Flow {
    /// Starts `wm-portal` with only the sandbox environment plus `environment`.
    /// A fake wm's pending client end goes along as `WAYLAND_SOCKET`.
    pub fn spawn(&mut self, arguments: &[&str], environment: &[(&str, &str)]) -> ChildId {
        let sandbox = &self.sandbox;
        let mut command = Command::new(env!("CARGO_BIN_EXE_wm-portal"));

        // No WAYLAND_DISPLAY and a private runtime dir: never the live session.
        command
            .args(arguments)
            .env_clear()
            .env("DBUS_SESSION_BUS_ADDRESS", &sandbox.address)
            .env("XDG_STATE_HOME", sandbox.state_home())
            .env("XDG_RUNTIME_DIR", sandbox.directory.join("runtime"))
            .env("XDG_CONFIG_HOME", sandbox.directory.join("config"))
            .env_remove("STILRA_CONFIG_FILE")
            .env("HOME", &sandbox.directory)
            .envs(environment.iter().copied())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        if let Some(socket) = self.wm.as_mut().and_then(|wm| wm.take_portal_end()) {
            let number = stilra_sys::inherit::descriptor(&mut command, &socket).unwrap();

            command.env("WAYLAND_SOCKET", number.to_string());
        }

        let mut process = command.spawn().unwrap();
        let stderr = process.stderr.take().unwrap();
        let index = self.children.len();

        self.poll
            .watch(stderr.as_fd(), CHILD_TOKEN + index as u64)
            .unwrap();
        self.children.push(Portal {
            process,
            stderr: Some(stderr),
            output: Vec::new(),
            status: None,
        });

        ChildId(index)
    }

    pub(super) fn child_output(&mut self, index: usize) {
        let child = &mut self.children[index];
        let stderr = child.stderr.as_mut().expect("watched until EOF");
        let mut chunk = [0; 4096];
        let count = stderr.read(&mut chunk).unwrap();

        child.output.extend_from_slice(&chunk[..count]);

        if count > 0 {
            return;
        }

        // EOF: the process has exited (it closed stderr by exiting).
        self.poll.unwatch(stderr.as_fd()).unwrap();
        child.stderr = None;
        child.status = Some(child.process.wait().unwrap());
    }

    /// Spawns the serving portal and waits until it owns its name.
    pub fn start_portal(&mut self, frontend: PeerId, environment: &[(&str, &str)]) -> ChildId {
        let portal = self.spawn(&[], environment);
        let owner = self.owner_change(frontend, PORTAL_NAME);

        assert!(!owner.is_empty(), "portal name lost instead of gained");

        portal
    }

    pub fn wait_exit(&mut self, child: ChildId) -> ExitStatus {
        self.until(|flow| flow.children[child.0].status.is_some());
        self.children[child.0].status.unwrap()
    }

    /// Kills a serving portal and waits until the bus dropped its name.
    pub fn stop_portal(&mut self, child: ChildId, frontend: PeerId) {
        self.children[child.0].process.kill().unwrap();
        self.wait_exit(child);

        let owner = self.owner_change(frontend, PORTAL_NAME);

        assert_eq!(owner, "", "portal name still owned");
    }

    /// Process id, for benches reading `/proc/<pid>`.
    pub fn pid(&self, child: ChildId) -> u32 {
        self.children[child.0].process.id()
    }

    /// CPU time the process has run so far (`/proc/<pid>/schedstat`), in
    /// ns: flows assert an idle portal does not spin.
    pub fn cpu_time_ns(&self, child: ChildId) -> u64 {
        let path = format!("/proc/{}/schedstat", self.pid(child));
        let schedstat = std::fs::read_to_string(path).unwrap();
        let on_cpu = schedstat.split_whitespace().next().unwrap();

        on_cpu.parse().unwrap()
    }

    pub fn log(&self, child: ChildId) -> String {
        self.children[child.0].log()
    }
}
