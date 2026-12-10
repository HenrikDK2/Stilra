//! Opt-in `perf record` beside a timed capture (perf.py `Perf`, `snapshot`, `tool_env`).
// TODO dedupe: perf::Perf (perf.rs is ported by another group; this is the capture-side copy)

use crate::json::{self, Dict, Style};
use crate::obj;
use crate::proc::read::{PROC, counters, entries, name_of};
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::Duration;

const CPU_HZ: i64 = 997;
const SIGINT: i64 = 2;

/// `(source, file, perf record flags)`.
fn events() -> [(&'static str, &'static str, Vec<String>); 2] {
    let words = |items: &[&str]| {
        items
            .iter()
            .map(|item| (*item).to_owned())
            .collect::<Vec<_>>()
    };

    let rate = CPU_HZ.to_string();

    [
        (
            "cpu",
            "perf.data",
            words(&[
                "-e",
                "software/cpu-clock/u",
                "-F",
                &rate,
                "--user-callchains",
                "--call-graph",
                "dwarf,8192",
            ]),
        ),
        (
            "off_cpu",
            "perf-offcpu.data",
            words(&[
                "-e",
                "software/dummy/u",
                "--off-cpu",
                "--off-cpu-thresh",
                "0",
            ]),
        ),
    ]
}

/// Process and thread start ticks of `pids` (`snapshot()`).
fn snapshot(pids: &[i64]) -> Dict {
    let mut processes = Dict::new();

    for pid in pids {
        let path = Path::new(PROC).join(pid.to_string());
        let Some(process) = counters(&path) else {
            continue;
        };

        let mut threads = Dict::new();

        for task in entries(&path.join("task")) {
            if let Some(thread) = counters(&task) {
                threads.insert(
                    name_of(&task),
                    thread.get("started").cloned().unwrap_or_default(),
                );
            }
        }

        processes.insert(
            pid.to_string(),
            obj! {
                "start" => process.get("started").cloned().unwrap_or_default(),
                "name" => process.get("name").cloned().unwrap_or_default(),
                "threads" => threads,
            },
        );
    }

    processes
}

fn stderr_path(data: &Path) -> PathBuf {
    data.with_extension("stderr")
}

/// Capture existing session members; record capability failures alongside the data.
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

impl Perf {
    /// `prepare` adjusts each child before spawn (the collector restores its signal mask).
    pub fn new(
        directory: &Path,
        pids: &[i64],
        enabled: bool,
        prepare: &dyn Fn(&mut Command),
    ) -> Self {
        let mut pids = pids.to_vec();
        pids.sort_unstable();
        pids.dedup();

        let before = if enabled {
            snapshot(&pids)
        } else {
            Dict::new()
        };

        let executable = if enabled {
            crate::host::which("perf")
        } else {
            None
        };
        let mut perf = Self {
            directory: directory.to_path_buf(),
            pids,
            children: Vec::new(),
            interrupted: false,
            status: Dict::new(),
            before,
            start_ns: stilra_sys::time::monotonic_ns(),
            end_ns: None,
        };

        for (source, name, flags) in events() {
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

            let path = directory.join(name);
            let targets: Vec<&str> = perf.before.keys().map(|key| key.as_str()).collect();
            let spawned = File::create(stderr_path(&path)).and_then(|errors| {
                let mut command = Command::new(executable);
                command
                    .args(["record", "-N", "--clockid", "monotonic"])
                    .args(&flags)
                    .args(["-p", &targets.join(","), "-o"])
                    .arg(&path)
                    .stdin(Stdio::inherit())
                    .stdout(Stdio::null())
                    .stderr(errors)
                    .envs([
                        ("LC_ALL", "C"),
                        ("DEBUGINFOD_URLS", ""),
                        ("PERF_CONFIG", "/dev/null"),
                    ]);
                stilra_sys::inherit::new_session(&mut command);
                prepare(&mut command);
                command.spawn()
            });

            match spawned {
                Ok(child) => perf.children.push((source, child)),
                Err(error) => {
                    let reason = crate::host::errno_text(&error);
                    let row = obj! { "status" => "unavailable", "reason" => reason };
                    perf.status.insert(source, row);
                }
            }
        }

        perf
    }

    pub fn interrupt(&mut self) {
        if self.interrupted {
            return;
        }

        self.interrupted = true;
        self.end_ns = Some(stilra_sys::time::monotonic_ns());

        for (_, child) in &self.children {
            // No safe kill(2) wrapper in stilra-sys: the `kill` tool delivers SIGINT.
            let _ = Command::new("kill")
                .args([format!("-{SIGINT}"), child.id().to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }

    pub fn close(&mut self) {
        if self.directory.join("perf-status.json").exists() && self.children.is_empty() {
            return;
        }

        self.interrupt();

        let after = if self.before.is_empty() {
            Dict::new()
        } else {
            snapshot(&self.pids)
        };
        let names: Vec<(&str, &str)> = events()
            .iter()
            .map(|(source, name, _)| (*source, *name))
            .collect();

        for (source, mut child) in std::mem::take(&mut self.children) {
            let name = names
                .iter()
                .find(|(known, _)| *known == source)
                .map_or("perf.data", |(_, name)| name);
            let path = self.directory.join(name);
            let code = exit_code(wait(&mut child));
            let mut diagnostic = String::new();

            if let Ok(errors) = File::open(stderr_path(&path)) {
                let _ = errors.take(4096).read_to_string(&mut diagnostic);
            }

            let diagnostic = diagnostic.trim();
            let succeeded = [0, -SIGINT, 128 + SIGINT].contains(&code);
            let available =
                succeeded && fs::metadata(&path).is_ok_and(|metadata| metadata.len() > 0);
            let reason = if available {
                "sampling and attach boundaries".to_owned()
            } else if diagnostic.is_empty() {
                format!("perf exit {code}")
            } else {
                diagnostic.to_owned()
            };
            self.status.insert(
                source,
                obj! {
                    "status" => if available { "partial" } else { "unavailable" },
                    "reason" => reason,
                    "start_ns" => self.start_ns,
                    "end_ns" => self.end_ns,
                },
            );

            if !available {
                let _ = fs::remove_file(&path);
            }
        }

        let mut identity = obj! {
            "before" => self.before.clone(),
            "after" => after,
            "sources" => self.status.clone(),
        };

        if let Some(boot) = crate::host::boot_id() {
            identity.set("boot_id", boot);
        }

        let mut text = json::dumps(&identity, Style::Spaced);
        text.push('\n');
        let _ = fs::write(self.directory.join("perf-status.json"), text);
    }
}

/// `child.wait(timeout=10)`, then kill and reap.
fn wait(child: &mut Child) -> Option<ExitStatus> {
    let deadline = crate::host::deadline_ns(Duration::from_secs(10));

    while stilra_sys::time::monotonic_ns() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => crate::host::pause(Duration::from_millis(10)),
            Err(_) => return None,
        }
    }

    let _ = child.kill();

    child.wait().ok()
}

/// Python `Popen.returncode`: negative signal numbers for signal deaths.
fn exit_code(status: Option<ExitStatus>) -> i64 {
    status.map_or(-1, |status| {
        i64::from(
            status
                .code()
                .unwrap_or_else(|| -status.signal().unwrap_or(0)),
        )
    })
}

impl Drop for Perf {
    fn drop(&mut self) {
        self.close();
    }
}
