//! One bench-idle owner-desktop run: session, load, measured window, probes.
//!
//! The wm runs at the owner's 5120x1440@120, scale 1.15, Vulkan (lavapipe), SDR or HDR.
//! Pacing scenarios (`idle_load::PACED`) run the KMS draw path on the fake clock; compose
//! scenarios run headless (on the fake KMS path lavapipe has no modifier-capable scanout
//! targets, so the wm would compose every frame on the CPU). A plain run reads only /proc (the
//! gated numbers); a profiled run adds wakes by source, copies and CPU frames from the trace and
//! is never gated.

use crate::common::Result;
use crate::frame::signal;
use crate::idle_evidence::evidence as profile_evidence;
use crate::idle_load::Load;
use crate::idle_probe::{classes, counters, rates};
use crate::idle_profile::{Profile, dump};
use crate::idle_scenarios::{CONFIG, PACED, output_size};
use crate::session::Session;
use regex_lite::Regex;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

pub const SIZE: &str = "5120x1440";
const REFRESH: &str = "120";
const SETTLE: Duration = Duration::from_secs(2);

/// Metrics of one measured window.
#[derive(Default, Clone)]
pub struct Run {
    pub metrics: BTreeMap<String, f64>,
    pub top: Vec<(String, f64)>,
    pub profile: Option<Profile>,
    /// Evidence lines of scenarios with their own report (roundtrip, notification).
    pub notes: Vec<String>,
}

impl Run {
    pub fn get(&self, key: &str) -> Option<f64> {
        self.metrics.get(key).copied()
    }
}

/// The Python scenario deadline: a hung scenario fails instead of waiting forever.
pub struct Deadline(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Deadline {
    pub fn new(seconds: u64, label: &str) -> Deadline {
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (flag, label) = (std::sync::Arc::clone(&done), label.to_owned());
        std::thread::spawn(move || {
            for _ in 0..seconds * 10 {
                std::thread::sleep(Duration::from_millis(100));

                if flag.load(std::sync::atomic::Ordering::Relaxed) {
                    return;
                }
            }

            eprintln!("{label}: timed out after {seconds} s");
            let _ = Command::new("pkill")
                .args(["-KILL", "-P", &std::process::id().to_string()])
                .status();
            std::process::exit(1);
        });

        Deadline(done)
    }
}

impl Drop for Deadline {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub fn profiles() -> PathBuf {
    let path = std::env::var_os("BENCH_IDLE_PROFILES")
        .map_or_else(|| PathBuf::from(".target/bench-idle"), PathBuf::from);

    // The wm resolves dump directories itself and takes absolute ones only.
    std::path::absolute(&path).unwrap_or(path)
}

pub fn session_args(name: &str, mode: &str) -> Vec<String> {
    let mut args: Vec<String> = [
        "--size",
        output_size(name).unwrap_or(SIZE),
        "--renderer",
        "vulkan",
        "--refresh",
        REFRESH,
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();

    if PACED.contains(&name) {
        args.extend(["--planes", "default", "--kms-fake", "clock"].map(String::from));
    }

    if mode == "hdr" {
        args.extend(["--hdr", "on"].map(String::from));
    }

    args
}

/// Composed frames in [start, end) seconds from the `--trace` file (ns stamps).
pub fn presents(trace: &str, start: f64, end: f64) -> u64 {
    trace
        .lines()
        .filter_map(|text| text.split_once(' '))
        .filter(|(stamp, rest)| {
            rest.starts_with("frame ")
                && stamp
                    .parse::<f64>()
                    .is_ok_and(|at| start * 1e9 <= at && at < end * 1e9)
        })
        .count() as u64
}

/// `strace -c -f` on the wm: ptrace works where tracefs does not. It slows the wm, so the pass
/// is separate from the gated runs.
struct Tracer {
    child: std::process::Child,
    summary: PathBuf,
}

impl Tracer {
    fn start(pid: u32, directory: &Path) -> Result<Tracer> {
        let summary = directory.join(format!("strace-{}.txt", std::process::id()));
        let child = Command::new("strace")
            .args(["-c", "-f", "-p", &pid.to_string(), "-o"])
            .arg(&summary)
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("strace: {e}"))?;
        std::thread::sleep(Duration::from_millis(300));

        Ok(Tracer { child, summary })
    }

    /// Detach and parse the summary: syscall → calls, most frequent first.
    fn stop(mut self) -> Result<Vec<(String, f64)>> {
        signal(self.child.id(), "INT")?;
        self.child.wait().map_err(|e| e.to_string())?;
        let row = Regex::new(r"^\s*[\d.]+\s+[\d.]+\s+\d+\s+(\d+)\s+(?:\d+\s+)?([a-z_0-9]+)\s*$")
            .map_err(|e| e.to_string())?;
        let mut calls: Vec<(String, f64)> = Vec::new();

        for text in fs::read_to_string(&self.summary)
            .map_err(|e| e.to_string())?
            .lines()
        {
            let Some(found) = row.captures(text) else {
                continue;
            };

            let (name, count) = (found[2].to_owned(), found[1].parse::<f64>().unwrap_or(0.0));

            match calls.iter_mut().find(|(n, _)| *n == name) {
                Some(entry) => entry.1 += count,
                None => calls.push((name, count)),
            }
        }

        calls.retain(|(name, _)| name != "total");
        calls.sort_by(|a, b| b.1.total_cmp(&a.1));

        Ok(calls)
    }
}

pub fn measure(
    bin: &Path,
    name: &str,
    mode: &str,
    seconds: f64,
    profiled: bool,
    strace: bool,
) -> Result<Run> {
    let directory = profiles().join(format!("{name}-{mode}"));
    let mut env: Vec<(&str, String)> = vec![("WM_VK_RENDER_NODE", "0".into())];

    if name == "callback-loop" {
        // A real session arms the stall watchdog (two `setitimer` per loop turn); the headless wm
        // only does with this variable, so the syscall gate sees the real cost.
        env.push(("WM_TEST_STALL_WATCHDOG", "1".into()));
    }

    if profiled {
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        let full = fs::canonicalize(&directory).map_err(|e| e.to_string())?;
        env.push(("WM_PROFILE", full.display().to_string()));
        env.push(("STILRA_PROFILE", "1".into()));
    }

    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let args = session_args(name, mode);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut session = Session::start(bin, &args, &env, Some(CONFIG))?;
    let mut load = Load::start(name, &mut session, bin)?;
    std::thread::sleep(SETTLE);
    let pid = session.wm_pid;

    let tracer = if strace {
        Some(Tracer::start(pid, &session.path)?)
    } else {
        None
    };
    let before = counters(pid)?;
    load.run(&mut session, seconds)?;
    let after = counters(pid)?;
    let memory = classes(pid)?;
    let calls = tracer.map(Tracer::stop).transpose()?.unwrap_or_default();

    if profiled {
        dump(&session.path, "wm-test", &directory)?;
    }

    session.finish()?;
    let trace = fs::read_to_string(session.path.join("trace")).map_err(|e| e.to_string())?;
    let mut run = Run {
        metrics: rates(&before, &after),
        ..Run::default()
    };

    let (window, frames) = (
        run.metrics["seconds"],
        presents(&trace, before.at, after.at) as f64,
    );
    let (commits, cycles) = (load.counts.commits as f64, load.counts.cycles as f64);
    run.metrics.extend(memory);
    let turns = run.metrics["turns"];
    let (minflt, cpu) = (run.metrics["minflt"], run.metrics["cpu"]);
    let mut put =
        |key: &str, value: Option<f64>| value.map(|v| run.metrics.insert(key.to_owned(), v));
    put("frames_s", Some(frames / window));
    put("turns_per_frame", (frames > 0.0).then(|| turns / frames));
    put("commits", Some(commits));
    put(
        "faults_per_commit",
        (commits > 0.0).then(|| minflt / commits),
    );
    put("cycles_s", Some(cycles / window));
    put("turns_per_cycle", (cycles > 0.0).then(|| turns / cycles));
    put(
        "cpu_per_cycle_us",
        (cycles > 0.0).then(|| 1e4 * cpu / (cycles / window)),
    );

    if strace && cycles > 0.0 {
        let total: f64 = calls.iter().map(|(_, n)| n).fold(0.0, |a, b| a + b);
        run.metrics
            .insert("syscalls_per_cycle".into(), total / cycles);
        run.top = calls
            .iter()
            .take(12)
            .map(|(n, c)| (n.clone(), c / cycles))
            .collect();
    }

    if profiled {
        run.profile = Some(profile_evidence(&directory, before.at, after.at)?);
    }

    Ok(run)
}
