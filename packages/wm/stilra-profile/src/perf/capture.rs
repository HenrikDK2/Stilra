//! Opt-in `perf record` of existing session members (perf.py `Perf`, `snapshot`).

use super::{EVENTS, exit_code, record_flags, tool_env, which};
use crate::json::{Dict, Style, dumps};
use crate::obj;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const SIGINT: i32 = 2;

// TODO dedupe: proc::read, proc::counters (name and start tick only).
fn counters(path: &Path) -> Option<(String, i64)> {
    let stat = std::fs::read(path.join("stat"))
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .ok()?;
    let end = stat.rfind(')')?;
    let fields: Vec<&str> = stat
        .get(end + 2..)
        .unwrap_or("")
        .split_whitespace()
        .collect();

    if fields.len() < 22 {
        return None;
    }

    let open = stat.find('(')?;

    Some((
        stat.get(open + 1..end).unwrap_or("").to_owned(),
        fields[19].parse().ok()?,
    ))
}

/// Python `snapshot(pids)`: process and thread start ticks by PID.
pub fn snapshot(pids: &[i64]) -> Dict {
    let mut processes = Dict::new();

    for pid in pids {
        let path = Path::new("/proc").join(pid.to_string());

        if let Some((name, started)) = counters(&path) {
            let mut threads = Dict::new();

            for task in std::fs::read_dir(path.join("task"))
                .into_iter()
                .flatten()
                .flatten()
            {
                if let Some((_, thread)) = counters(&task.path()) {
                    threads.insert(task.file_name().to_string_lossy().into_owned(), thread);
                }
            }

            processes.insert(
                pid.to_string(),
                obj! { "start" => started, "name" => name, "threads" => threads },
            );
        }
    }

    processes
}

/// Capture existing session members; record capability failures alongside the data.
#[expect(dead_code, reason = "used by the capture side once it is ported")]
pub struct Perf {
    directory: PathBuf,
    pids: Vec<i64>,
    children: Vec<(&'static str, Child)>,
    interrupted: bool,
    status: Dict,
    before: Dict,
    start_ns: u64,
    end_ns: Option<u64>,
}

#[expect(dead_code, reason = "used by the capture side once it is ported")]
impl Perf {
    pub fn new(directory: &Path, pids: &[i64], enabled: bool) -> Self {
        let mut pids = pids.to_vec();
        pids.sort_unstable();
        pids.dedup();

        let before = if enabled {
            snapshot(&pids)
        } else {
            Dict::new()
        };
        let executable = if enabled { which("perf") } else { None };
        let mut perf = Perf {
            directory: directory.to_path_buf(),
            pids,
            children: Vec::new(),
            interrupted: false,
            status: Dict::new(),
            before,
            start_ns: stilra_sys::time::monotonic_ns(),
            end_ns: None,
        };

        for (source, name) in EVENTS {
            let Some(executable) = executable.as_ref().filter(|_| !perf.before.is_empty()) else {
                let reason = if enabled {
                    "perf missing or no target"
                } else {
                    "disabled"
                };
                perf.status.insert(
                    source,
                    obj! { "status" => "unavailable", "reason" => reason },
                );
                continue;
            };

            match perf.spawn(executable, source, &directory.join(name)) {
                Ok(child) => perf.children.push((source, child)),
                Err(error) => {
                    let reason = super::os_error(&error, executable.as_os_str());
                    perf.status.insert(
                        source,
                        obj! { "status" => "unavailable", "reason" => reason },
                    );
                }
            }
        }

        perf
    }

    fn spawn(&self, executable: &Path, source: &str, path: &Path) -> io::Result<Child> {
        let errors = File::create(path.with_extension("stderr"))?;
        let targets: Vec<&str> = self.before.keys().map(|key| key.as_str()).collect();
        let mut command = Command::new(executable);
        command
            .args(["record", "-N", "--clockid", "monotonic"])
            .args(record_flags(source));
        command.arg("-p").arg(targets.join(",")).arg("-o").arg(path);
        command.stdout(Stdio::null()).stderr(errors);
        tool_env(&mut command);
        stilra_sys::inherit::new_session(&mut command);

        command.spawn()
    }

    pub fn interrupt(&mut self) {
        if self.interrupted {
            return;
        }

        self.interrupted = true;
        self.end_ns = Some(stilra_sys::time::monotonic_ns());

        for (_, child) in &self.children {
            let _ = Command::new("kill")
                .arg(format!("-{SIGINT}"))
                .arg(child.id().to_string())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }

    fn wait(child: &mut Child) -> i32 {
        let deadline = crate::host::deadline_ns(Duration::from_secs(10));

        loop {
            match child.try_wait() {
                Ok(Some(status)) => return exit_code(status),
                Ok(None) if stilra_sys::time::monotonic_ns() < deadline => {
                    crate::host::pause(Duration::from_millis(10));
                }
                _ => break,
            }
        }

        let _ = child.kill();

        child.wait().map_or(-9, exit_code)
    }

    pub fn close(&mut self) -> io::Result<()> {
        if self.directory.join("perf-status.json").exists() && self.children.is_empty() {
            return Ok(());
        }

        self.interrupt();

        let after = if self.before.is_empty() {
            Dict::new()
        } else {
            snapshot(&self.pids)
        };

        for (source, mut child) in std::mem::take(&mut self.children) {
            let path = self.directory.join(super::data_file(source));
            let status = Self::wait(&mut child);
            let mut diagnostic = String::new();
            File::open(path.with_extension("stderr"))?.read_to_string(&mut diagnostic)?;
            let diagnostic: String = diagnostic
                .chars()
                .take(4096)
                .collect::<String>()
                .trim()
                .to_owned();
            let succeeded = [0, -SIGINT, 128 + SIGINT].contains(&status);
            let available = succeeded && path.metadata().is_ok_and(|meta| meta.len() > 0);

            let reason = if available {
                "sampling and attach boundaries".to_owned()
            } else if diagnostic.is_empty() {
                format!("perf exit {status}")
            } else {
                diagnostic
            };
            let row = obj! {
                "status" => if available { "partial" } else { "unavailable" },
                "reason" => reason,
                "start_ns" => self.start_ns,
                "end_ns" => self.end_ns,
            };

            self.status.insert(source, row);

            if !available {
                let _ = std::fs::remove_file(&path);
            }
        }

        let mut identity = obj! {
            "before" => self.before.clone(),
            "after" => after,
            "sources" => self.status.clone(),
        };

        if let Ok(boot) = std::fs::read_to_string("/proc/sys/kernel/random/boot_id") {
            identity.set("boot_id", boot.trim());
        }

        std::fs::write(
            self.directory.join("perf-status.json"),
            dumps(&identity, Style::Spaced) + "\n",
        )
    }
}
