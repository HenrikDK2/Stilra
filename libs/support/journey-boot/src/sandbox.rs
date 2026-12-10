//! One bwrap sandbox per case and a teardown that leaves no process behind.
//!
//! Teardown kills the sandbox's pid-namespace init (bwrap's pid 1) with SIGKILL. The kernel then
//! kills every process of the namespace and reaps them before the init itself is reaped, so
//! when the outer bwrap (the init's parent, our child) exits nothing of the case runs. The
//! harness then scans `/proc` for any process still in that pid namespace and reports the
//! count; the pilot requires zero.

use crate::flags::{self, Mounts};
use crate::host::{CaseDir, Host};
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub struct Sandbox {
    bwrap: Child,
    /// Host pid of the namespace's init (bwrap's pid 1).
    init: u32,
    /// Inode of the case's pid namespace (`/proc/PID/ns/pid`).
    namespace: u64,
    /// Time from spawn until the agent accepted connections.
    pub startup: Duration,
}

/// Every host pid in pid namespace `inode`.
pub fn processes_in(inode: u64) -> Vec<u32> {
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };

    entries
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok())
        .filter(|pid| namespace_of(*pid) == Some(inode))
        .collect()
}

fn namespace_of(pid: u32) -> Option<u64> {
    let link = fs::read_link(format!("/proc/{pid}/ns/pid")).ok()?;
    let text = link.to_str()?;

    text.strip_prefix("pid:[")?.strip_suffix(']')?.parse().ok()
}

fn children(pid: u32) -> Vec<u32> {
    fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"))
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(|pid| pid.parse().ok())
        .collect()
}

/// Environment of every process in the case: nothing from the host but the dev-shell paths.
pub fn environment(host: &Host, extra: &[(&str, String)]) -> Vec<(String, OsString)> {
    let runtime = flags::runtime_dir(host.uid);
    let home = flags::HOME;
    let mut env: Vec<(String, OsString)> = host.passthrough.clone();
    let mut set = |key: &str, value: String| env.push((key.to_owned(), value.into()));
    set(
        "PATH",
        format!("{runtime}/shims:{}:{}", flags::BIN, host.path),
    );
    set("HOME", home.into());
    set("USER", host.user.clone());
    set("LOGNAME", host.user.clone());
    set("XDG_RUNTIME_DIR", runtime.clone());

    for (key, sub) in [
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_STATE_HOME", "state"),
        ("XDG_CACHE_HOME", "cache"),
        ("XDG_DATA_HOME", "data"),
    ] {
        set(key, format!("{home}/{sub}"));
    }

    set(
        "DBUS_SESSION_BUS_ADDRESS",
        format!("unix:path={runtime}/bus"),
    );
    set(
        "DBUS_SYSTEM_BUS_ADDRESS",
        format!("unix:path={runtime}/system-bus"),
    );
    set("TMPDIR", "/tmp".into());

    for (key, value) in extra {
        set(key, value.clone());
    }

    env
}

impl Sandbox {
    /// Start the sandbox with the agent as its command; return once the agent listens.
    pub fn start(host: &Host, dir: &CaseDir, env: &[(String, OsString)]) -> io::Result<Self> {
        let started = Instant::now();
        let mounts = Mounts {
            binaries: host.binaries.clone(),
            agent: std::env::current_exe()?,
            home: dir.home.clone(),
            runtime: dir.runtime.clone(),
            logs: dir.logs.clone(),
            fonts: host.fonts.clone(),
            shell: host.shell.clone(),
            env: host.env.clone(),
        };

        let mut command = Command::new("bwrap");
        command.args(flags::arguments(&flags::flags(&mounts, host.uid)));

        for (key, value) in env {
            command.arg("--setenv").arg(key).arg(value);
        }

        let socket = format!("{}/agent.sock", flags::runtime_dir(host.uid));
        command
            .args(["--", flags::AGENT, "agent", &socket, flags::LOGS])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(fs::File::create(dir.logs.join("sandbox.log"))?);
        let mut bwrap = command.spawn()?;
        let stdout = bwrap
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("no stdout"))?;
        let mut line = String::new();
        BufReader::new(stdout).read_line(&mut line)?;

        if line.trim() != "ready" {
            let _ = bwrap.kill();
            let _ = bwrap.wait();
            let log = fs::read_to_string(dir.logs.join("sandbox.log")).unwrap_or_default();
            return Err(io::Error::other(format!("sandbox did not start: {log}")));
        }

        let init = *children(bwrap.id())
            .first()
            .ok_or_else(|| io::Error::other("sandbox has no init"))?;
        let namespace = namespace_of(init).ok_or_else(|| io::Error::other("no pid namespace"))?;

        if Some(namespace) == namespace_of(std::process::id()) {
            return Err(io::Error::other("sandbox shares the harness pid namespace"));
        }

        Ok(Self {
            bwrap,
            init,
            namespace,
            startup: started.elapsed(),
        })
    }

    pub fn namespace(&self) -> u64 {
        self.namespace
    }

    /// Host pids of every process named `comm` in the sandbox.
    pub fn find(&self, comm: &str) -> Vec<u32> {
        processes_in(self.namespace)
            .into_iter()
            .filter(|pid| {
                fs::read_to_string(format!("/proc/{pid}/comm"))
                    .is_ok_and(|text| text.trim() == comm)
            })
            .collect()
    }

    /// Kill the namespace and wait for it to end; return the pids still in it (should be none).
    pub fn teardown(mut self) -> io::Result<Vec<u32>> {
        let killed = Command::new("kill")
            .args(["-s", "KILL", &self.init.to_string()])
            .status()?;

        if !killed.success() {
            // The init already ended (agent exit); bwrap is exiting on its own.
            let _ = self.bwrap.kill();
        }

        self.bwrap.wait()?;

        Ok(processes_in(self.namespace))
    }
}
