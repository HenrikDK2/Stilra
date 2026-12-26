//! One bwrap sandbox per case, with an exit barrier once its init is validated.
//!
//! Teardown kills the sandbox's pid-namespace init (bwrap's pid 1) with SIGKILL. The kernel then
//! kills and reaps the namespace's processes before the init's pidfd reports exit. Waiting on
//! that descriptor is the completion barrier; bwrap can exit earlier. The harness also scans
//! `/proc` for survivors; the pilot requires zero. Before bwrap supplies a valid init identity,
//! only the owned direct child can be killed and reaped on startup errors.

use crate::flags::{self, Mounts};
use crate::host::{CaseDir, Host};
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use stilra_sys::{event::Poll, inherit, peercred::PeerProcess};
use stilra_test::KillOnDrop;

mod startup;

pub struct Sandbox {
    bwrap: KillOnDrop,
    /// Stable handle of the validated namespace init, never a recycled numeric PID.
    init: PeerProcess,
    exited: Poll,
    stopped: bool,
    /// Inode of the case's pid namespace (`/proc/PID/ns/pid`).
    namespace: u64,
    /// Time from spawn until the agent accepted connections.
    pub startup: Duration,
}

/// Every host pid in pid namespace `inode`.
pub fn processes_in(inode: u64) -> Vec<u32> {
    scan(std::path::Path::new("/proc"), inode).expect("observe sandbox processes")
}

fn scan(root: &std::path::Path, inode: u64) -> io::Result<Vec<u32>> {
    scan_with(root, inode, read_namespace)
}

fn scan_with(
    root: &std::path::Path,
    inode: u64,
    namespace: impl Fn(&std::path::Path) -> io::Result<u64>,
) -> io::Result<Vec<u32>> {
    use std::os::unix::fs::MetadataExt;
    let uid = fs::metadata("/proc/self")?.uid();
    let nested = inode != namespace_of(std::process::id())?;
    let mut pids = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };

        match namespace(&entry.path()) {
            Ok(found) if found == inode => pids.push(pid),
            Ok(_) => {}
            Err(error) if vanished(&error) || error.kind() == io::ErrorKind::PermissionDenied => {
                let path = entry.path();
                match entry.metadata() {
                    // Bubblewrap runs as this uid. Other users can hide their namespaces.
                    Ok(owner)
                        if owner.uid() != uid
                            && error.kind() == io::ErrorKind::PermissionDenied =>
                    {
                        continue;
                    }
                    Ok(_) => {}
                    Err(gone) if vanished(&gone) => continue,
                    Err(other) => return Err(other),
                }

                if !nested || !host_only_or_gone(&path, pid)? {
                    return Err(io::Error::new(
                        error.kind(),
                        format!("observe PID {pid}: {error}"),
                    ));
                }
            }
            Err(error) => return Err(error),
        }
    }
    Ok(pids)
}

// Procfs can report ESRCH as a task exits after its directory was listed.
fn vanished(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::NotFound || error.raw_os_error() == Some(3)
}

/// The leftmost NSpid is relative to this procfs mount. A sandbox has a distinct
/// child PID namespace, so a member must have at least one more ID. Process names
/// need not be UTF-8. Never infer absence from an unreadable or ambiguous record.
fn host_only_or_gone(path: &std::path::Path, pid: u32) -> io::Result<bool> {
    let status = match fs::read(path.join("status")) {
        Ok(status) => status,
        Err(error) if vanished(&error) => return Ok(!path.try_exists()?),
        Err(error) => return Err(error),
    };

    let mut ids = status
        .split(|byte| *byte == b'\n')
        .filter_map(|line| line.strip_prefix(b"NSpid:"));
    Ok(ids
        .next()
        .is_some_and(|id| id.trim_ascii() == pid.to_string().as_bytes())
        && ids.next().is_none())
}

fn read_namespace(process: &std::path::Path) -> io::Result<u64> {
    let link = fs::read_link(process.join("ns/pid"))?;
    link.to_str()
        .and_then(|s| s.strip_prefix("pid:["))
        .and_then(|s| s.strip_suffix(']'))
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| io::Error::other("invalid pid namespace"))
}

fn namespace_of(pid: u32) -> io::Result<u64> {
    read_namespace(&std::path::Path::new("/proc").join(pid.to_string()))
}
fn children(pid: u32) -> io::Result<Vec<u32>> {
    fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"))?
        .split_whitespace()
        .map(|pid| pid.parse().map_err(io::Error::other))
        .collect()
}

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
            agent: host.agent(),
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

        let (info, writer) = io::pipe()?;
        let descriptor = inherit::descriptor(&mut command, &writer)?;
        // A separate descriptor: bwrap closes the info descriptor in its child before exec.
        command.args(["--info-fd", &descriptor.to_string()]);
        let socket = format!("{}/agent.sock", flags::runtime_dir(host.uid));
        command
            .args(["--", flags::AGENT, "agent", &socket, flags::LOGS])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(fs::File::create(dir.logs.join("sandbox.log"))?);
        let bwrap = KillOnDrop::spawn(&mut command)?;
        // The pre-exec closure also owns a writer; neither parent copy may prevent EOF.
        drop(command);
        drop(writer);
        let pid = startup::read_pid(info)?;
        let (init, exited, namespace) = startup::identity(bwrap.id(), pid)?;
        let mut sandbox = Self {
            bwrap,
            init,
            exited,
            stopped: false,
            namespace,
            startup: Duration::ZERO,
        };
        let stdout = sandbox
            .bwrap
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("no stdout"))?;
        let mut line = String::new();
        BufReader::new(stdout).read_line(&mut line)?;

        if line.trim() != "ready" {
            let _ = sandbox.stop();
            let log = fs::read_to_string(dir.logs.join("sandbox.log")).unwrap_or_default();
            return Err(io::Error::other(format!("sandbox did not start: {log}")));
        }

        sandbox.startup = started.elapsed();

        Ok(sandbox)
    }

    pub fn namespace(&self) -> u64 {
        self.namespace
    }

    /// Host pids of every process named `comm` in the sandbox.
    pub fn find(&self, comm: &str) -> Vec<u32> {
        processes_in(self.namespace)
            .into_iter()
            .filter(|pid| {
                fs::read_to_string(format!("/proc/{pid}/comm")).map_or_else(
                    |error| match error.kind() {
                        io::ErrorKind::NotFound => false,
                        _ => panic!("read process {pid}: {error}"),
                    },
                    |text| text.trim() == comm,
                )
            })
            .collect()
    }

    /// Kill the namespace and wait for it to end; return the pids still in it (should be none).
    pub fn teardown(mut self) -> io::Result<Vec<u32>> {
        self.stop()?;

        scan(std::path::Path::new("/proc"), self.namespace)
    }

    fn stop(&mut self) -> io::Result<()> {
        if self.stopped {
            return Ok(());
        }

        if self.init.force_terminate().is_err() {
            // The init may already have exited. Only our unreaped child is a fallback target.
            self.bwrap.kill()?;
        }

        self.exited.wait()?;
        self.bwrap.wait()?;
        self.stopped = true;

        Ok(())
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        // A constructor/caller error keeps its original error while ownership unwinds.
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests;
