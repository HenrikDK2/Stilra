//! bench-idle cases: renderer vulkan x {sdr,hdr} x {0,5 windows} x {profile on/off} and pointer
//! motion. Memory split, per-thread CPU and wakeups come straight from /proc.

use crate::client::{Pipes, Proc};
use crate::common::Result;
use crate::frame::signal;
use crate::idle_probe::{fields, ticks};
use crate::idle_run::SIZE;
use crate::idle_scenarios::drain;
use crate::idle_smaps::{smaps, split};
use crate::session::Session;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const SETTLE: Duration = Duration::from_secs(3);
const MOTION_STEP_MS: u64 = 8;
/// (mode, windows, profile, motion)
type Tally = Vec<(String, f64)>;
pub type Case = (&'static str, usize, bool, bool);

pub const CASES: [Case; 10] = [
    ("sdr", 0, true, false),
    ("sdr", 0, false, false),
    ("hdr", 0, true, false),
    ("hdr", 0, false, false),
    ("sdr", 5, true, false),
    ("hdr", 5, true, false),
    ("sdr", 5, true, true),
    ("hdr", 5, true, true),
    ("sdr", 5, false, true),
    ("hdr", 5, false, true),
];

/// Thresholds (RSS MiB, CPU % of one core, wakes/s) at measured-after values on lavapipe
/// (headless: libLLVM ~60 MiB is a test-only cost). Profiler-on limits are base values.
pub fn limits((mode, windows, profile, motion): Case) -> [(&'static str, f64); 3] {
    let rss = match (mode, windows) {
        ("sdr", 0) => 145.0,
        ("sdr", _) => 165.0,
        (_, 0) => 245.0,
        _ => 255.0,
    };

    let (cpu, wakes) = match (motion, profile) {
        (true, _) => (8.0, 700.0),
        (false, true) => (0.7, 5.0),
        (false, false) => (0.05, 0.5),
    };

    [("rss", rss), ("cpu", cpu), ("wakes", wakes)]
}

pub fn label((mode, windows, profile, motion): Case) -> String {
    format!(
        "{mode}-{windows}w-{}{}",
        if profile { "prof" } else { "noprof" },
        if motion { "-motion" } else { "" }
    )
}

/// {tid: (comm, utime+stime ticks, context switches)}
fn threads(pid: u32) -> Result<BTreeMap<u32, (String, f64, f64)>> {
    let mut result = BTreeMap::new();

    for task in fs::read_dir(format!("/proc/{pid}/task")).map_err(|e| e.to_string())? {
        let path = task.map_err(|e| e.to_string())?.path();
        let tid = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.parse::<u32>().ok())
            .unwrap_or(0);
        let (Ok(stat), Ok(status)) = (
            fs::read_to_string(path.join("stat")),
            fields(&path.join("status").display().to_string()),
        ) else {
            continue;
        };
        let (Some(open), Some(close)) = (stat.find('('), stat.rfind(')')) else {
            continue;
        };

        let rest: Vec<&str> = stat[close + 2..].split_whitespace().collect();
        let spent = rest
            .get(11)
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
            + rest
                .get(12)
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0);
        let switches = status.get("voluntary_ctxt_switches").unwrap_or(&0)
            + status.get("nonvoluntary_ctxt_switches").unwrap_or(&0);
        result.insert(
            tid,
            (stat[open + 1..close].to_owned(), spent, switches as f64),
        );
    }

    Ok(result)
}

/// Python's `round()` printed like `repr`: no trailing zeros.
pub fn py(value: f64, digits: usize) -> String {
    format!(
        "{:?}",
        format!("{value:.digits$}").parse::<f64>().unwrap_or(0.0)
    )
}

fn dict(items: &[(String, f64)], digits: usize) -> String {
    let body: Vec<String> = items
        .iter()
        .map(|(k, v)| format!("'{k}': {}", py(*v, digits)))
        .collect();

    format!("{{{}}}", body.join(", "))
}

pub fn measure(bin: &Path, case: Case, seconds: u64) -> Result<(Vec<String>, Vec<String>)> {
    let (mode, windows, profile, motion) = case;
    let mut env = vec![("WM_VK_RENDER_NODE", "0"), ("WM_BENCH_SIZE", SIZE)];

    if profile {
        env.push(("STILRA_PROFILE", "1"));
    }

    let mut args = vec!["--size", SIZE, "--renderer", "vulkan"];

    if mode == "hdr" {
        args.extend(["--hdr", "on"]);
    }

    let mut session = Session::start(bin, &args, &env, None)?;
    let mut clients = Vec::new();

    for index in 0..windows {
        clients.push(session.client(&(40 + index * 30).to_string(), &[])?);
    }

    let mut pointer = if motion {
        Some(session.bench_tool(
            &["pointer"],
            Pipes {
                stdin: true,
                stdout: true,
                stderr: false,
            },
        )?)
    } else {
        None
    };

    if let Some(out) = pointer.as_mut().and_then(|p| p.stdout.take()) {
        drain(out);
    }

    std::thread::sleep(SETTLE);
    let pid = session.wm_pid;
    let (before, start) = (threads(pid)?, std::time::Instant::now());
    let strace = std::env::var("BENCH_IDLE_STRACE").ok().map(|file| {
        let extra = std::env::var("BENCH_IDLE_ARGS").unwrap_or_else(|_| "-c".into());
        Command::new("strace")
            .args(extra.split_whitespace())
            .args(["-f", "-p", &pid.to_string(), "-o", &file])
            .stderr(Stdio::null())
            .spawn()
    });

    window(pointer.as_mut(), start, seconds)?;

    let (after, elapsed) = (threads(pid)?, start.elapsed().as_secs_f64());
    let memory = fields(&format!("/proc/{pid}/smaps_rollup"))?;
    let status = fields(&format!("/proc/{pid}/status"))?;
    let rows = smaps(pid)?;

    if let Some(Ok(tracer)) = strace {
        let _ = signal(tracer.id(), "INT");
    }

    drop(clients);
    session.finish()?;

    Ok(summarize(
        case,
        &Sampled {
            before: &before,
            after: &after,
            elapsed,
        },
        &(memory, status, rows),
    ))
}

type Mem = (
    BTreeMap<String, i64>,
    BTreeMap<String, i64>,
    Vec<(String, String, i64)>,
);

struct Sampled<'a> {
    before: &'a Threads,
    after: &'a Threads,
    elapsed: f64,
}

type Threads = BTreeMap<u32, (String, f64, f64)>;

/// Hold the window open: pointer motion if there is a pointer client, else just wait.
fn window(pointer: Option<&mut Proc>, start: std::time::Instant, seconds: u64) -> Result<()> {
    if let Some(pointer) = pointer {
        let mut x = 100u64;

        while start.elapsed().as_secs() < seconds {
            x = 100 + (x - 100 + 7) % 3000;
            pointer.send(&format!("move {x} 400\nsleep {MOTION_STEP_MS}\n"))?;
            std::thread::sleep(Duration::from_millis(MOTION_STEP_MS));
        }
    } else {
        std::thread::sleep(Duration::from_secs(seconds));
    }

    Ok(())
}

fn summarize(case: Case, sampled: &Sampled, mem: &Mem) -> (Vec<String>, Vec<String>) {
    let (before, after, elapsed) = (sampled.before, sampled.after, sampled.elapsed);
    let (memory, status, rows) = mem;
    let hertz = ticks().unwrap_or(100.0);
    let at = |tid: &u32| before.get(tid).cloned().unwrap_or_default();
    let (mut wakes, mut busy) = (0.0, 0.0);
    let (mut per_thread, mut cpu_thread) = (Tally::new(), Tally::new());
    let add =
        |list: &mut Tally, comm: &str, value: f64| match list.iter_mut().find(|(n, _)| n == comm) {
            Some(entry) => entry.1 += value,
            None => list.push((comm.to_owned(), value)),
        };

    for (tid, (comm, spent, switches)) in after {
        let (_, spent_before, switches_before) = at(tid);
        busy += spent - spent_before;
        wakes += switches - switches_before;
        add(&mut per_thread, comm, switches - switches_before);
        add(&mut cpu_thread, comm, spent - spent_before);
    }

    let value =
        |map: &BTreeMap<String, i64>, key: &str| *map.get(key).unwrap_or(&0) as f64 / 1024.0;
    let (rss, cpu, rate) = (
        value(status, "VmRSS"),
        busy / hertz / elapsed * 100.0,
        wakes / elapsed,
    );
    let mut parts: Vec<(String, f64)> = split(rows).into_iter().collect();
    parts.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut big: Vec<(f64, String)> = rows
        .iter()
        .map(|(name, range, kib)| (*kib as f64 / 1024.0, format!("{name} {range}")))
        .collect();
    big.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)));
    let busy_threads: Vec<(String, f64)> = per_thread
        .iter()
        .map(|(k, v)| (k.clone(), v / elapsed))
        .filter(|(_, v)| *v >= 0.5)
        .collect();
    let cpu_threads: Vec<(String, f64)> = cpu_thread
        .iter()
        .filter(|(_, v)| *v != 0.0)
        .map(|(k, v)| (k.clone(), v / hertz / elapsed * 100.0))
        .collect();
    let name = label(case);
    let mut out = vec![
        format!(
            "| {name} | {rss:.1} | {:.1} | {:.1} | {:.1} | {cpu:.2} | {rate:.1} |",
            value(memory, "Pss"),
            value(memory, "Pss_Anon"),
            value(memory, "Pss_Shmem")
        ),
        format!("  split MiB: {}", dict(&parts, 1)),
        format!("  cpu % by thread: {}", dict(&cpu_threads, 2)),
        format!("  wakes/s by thread: {}", dict(&busy_threads, 1)),
    ];
    out.extend(
        big.iter()
            .take(5)
            .map(|(size, mapping)| format!("  {size:7.1} MiB {mapping}")),
    );

    let mut failures = Vec::new();

    for (key, bound) in limits(case) {
        let got = match key {
            "rss" => rss,
            "cpu" => cpu,
            _ => rate,
        };

        if got > bound {
            failures.push(format!("{name}: {key} {got:.2} > {bound}"));
        }
    }

    (out, failures)
}
