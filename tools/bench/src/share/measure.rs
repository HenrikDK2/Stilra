//! Per consumer frame: compose->wake µs, damaged share, repeated pts; portal CPU µs/frame.

use super::checks::{format_line, stream_size};
use super::consumer::Consumer;
use super::sandbox::{Output, Sandbox, TIMEOUT};
use crate::common::Result;
use crate::common::json::Json;
use crate::stage::public::{counters, cpu_time, fields};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};

const WARMUP: usize = 20;
pub const FRAMES: usize = 240;

/// Bench content (wm-bench surface animate), as in scripts/bench/bench-capture.
pub const CONTENT: [(&str, [(&str, &str); 2]); 2] = [
    (
        "full",
        [("WM_BENCH_CONTENT", "photo"), ("WM_BENCH_DAMAGE", "full")],
    ),
    (
        "typing",
        [("WM_BENCH_CONTENT", "text"), ("WM_BENCH_DAMAGE", "cell")],
    ),
];

/// One measured stream: what the table and the `--suite` JSON rows print.
pub struct Measured {
    pub hop: Vec<f64>,
    pub cpu: f64,
    pub damage: f64,
    pub repeats: usize,
    latency_ns: Vec<i64>,
    cpu_ns_per_frame: i64,
    pss_kib: i64,
    rss_kib: i64,
    wakeups: i64,
}

/// Nearest-rank summary of samples (bench_stats.stats); null fields when empty.
pub fn stats(values: &[f64]) -> Json {
    let mut ordered = values.to_vec();
    ordered.sort_by(f64::total_cmp);
    let rank = |percentile: usize| {
        let index = (ordered.len() * percentile).div_ceil(100);

        index
            .checked_sub(1)
            .and_then(|index| ordered.get(index))
            .map_or(Json::Null, |value| Json::Num(*value))
    };

    let edge = |value: Option<&f64>| value.map_or(Json::Null, |value| Json::Num(*value));

    Json::Obj(vec![
        ("n".into(), Json::Num(ordered.len() as f64)),
        ("min".into(), edge(ordered.first())),
        ("p50".into(), rank(50)),
        ("p95".into(), rank(95)),
        ("p99".into(), rank(99)),
        ("max".into(), edge(ordered.last())),
    ])
}

pub fn percentile(values: &[f64], percentile: usize) -> f64 {
    stats(values)
        .get(&format!("p{percentile}"))
        .as_f64()
        .unwrap_or(f64::NAN)
}

impl Measured {
    /// The JSON row, keys in the Python driver's order; `operation` comes last.
    pub fn row(&self, operation: &str) -> Json {
        let latency: Vec<f64> = self.latency_ns.iter().map(|value| *value as f64).collect();

        Json::Obj(vec![
            ("hop".into(), stats(&self.hop)),
            ("cpu".into(), Json::Num(self.cpu)),
            ("damage".into(), Json::Num(self.damage)),
            ("repeats".into(), Json::Num(self.repeats as f64)),
            ("latency_ns".into(), stats(&latency)),
            (
                "cpu_ns_per_frame".into(),
                Json::Num(self.cpu_ns_per_frame as f64),
            ),
            ("pss_kib".into(), Json::Num(self.pss_kib as f64)),
            ("rss_kib".into(), Json::Num(self.rss_kib as f64)),
            ("wakeups".into(), Json::Num(self.wakeups as f64)),
            ("operation".into(), Json::Str(operation.into())),
        ])
    }
}

fn number(frame: &BTreeMap<String, String>, key: &str) -> Result<i64> {
    frame
        .get(key)
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| format!("consumer frame without {key}: {frame:?}"))
}

/// Damaged fraction of the stream area in one consumer frame line.
fn damaged_share(frame: &BTreeMap<String, String>, stream: (u32, u32)) -> f64 {
    let area: u64 = frame
        .get("rects")
        .map(String::as_str)
        .unwrap_or_default()
        .split(';')
        .filter_map(|rect| {
            let numbers: Vec<u64> = rect.split(',').filter_map(|n| n.parse().ok()).collect();

            Some(numbers.get(2)? * numbers.get(3)?)
        })
        .sum();

    area as f64 / (f64::from(stream.0) * f64::from(stream.1))
}

/// Surface commit timestamps read so far (non-blocking, as the Python select(0) read).
fn read_commits(lines: &Receiver<String>, commits: &mut Vec<i64>) {
    for line in lines.try_iter() {
        if let Some(stamp) = line.strip_prefix("commit ") {
            commits.extend(
                stamp
                    .split_whitespace()
                    .next()
                    .and_then(|n| n.parse::<i64>().ok()),
            );
        }
    }
}

fn kib(pid: u32, file: &str, key: &str) -> Result<i64> {
    let values = fields(Path::new(&format!("/proc/{pid}/{file}")))?;

    values
        .get(key)
        .copied()
        .ok_or_else(|| format!("{file} of {pid} has no {key}"))
}

/// Measures one content kind; `native` streams at output size and times from surface commits.
/// The consumer side of a bench run: which binary reads the stream, at what size and memory.
pub struct Stream<'a> {
    pub binary: &'a Path,
    pub output: (u32, u32),
    pub dmabuf: bool,
}

pub fn bench(
    sandbox: &mut Sandbox,
    stream: &Stream,
    content: &str,
    count: usize,
    native: bool,
) -> Result<Measured> {
    let Stream {
        binary,
        output,
        dmabuf,
    } = *stream;
    let (surface_pid, lines) = surface(sandbox, content, native)?;
    let mut consumer = Consumer::start(sandbox, binary, output, &[], dmabuf)?;
    let format = consumer.expect("format")?;
    let (width, height) = if native { output } else { stream_size(output) };

    if format != format_line(width, height, dmabuf) {
        return Err(format!("{format:?} for a {width}x{height} stream"));
    }

    let portal = sandbox.portal_pid()?;
    let mut commits = Vec::new();

    for _ in 0..WARMUP {
        consumer.frame()?;

        if native {
            read_commits(&lines, &mut commits);
        }
    }

    let before = counters(sandbox.wm_pid)?;
    let mut cpu = cpu_time(portal)?;
    let mut frames = Vec::with_capacity(count);

    for _ in 0..count {
        frames.push(consumer.frame()?);

        if native {
            read_commits(&lines, &mut commits);
        }
    }

    cpu = cpu_time(portal)? - cpu;
    let after = counters(sandbox.wm_pid)?;
    let pss_kib = kib(sandbox.wm_pid, "smaps_rollup", "Pss")? + kib(portal, "smaps_rollup", "Pss")?;
    let rss_kib = kib(sandbox.wm_pid, "status", "VmHWM")? + kib(portal, "status", "VmHWM")?;
    consumer.stop()?;
    let _ = crate::frame::signal(surface_pid, "KILL");

    let mut latency = Vec::with_capacity(count);

    for frame in &frames {
        latency.push(number(frame, "wake")? - number(frame, "pts")?);
    }

    let hop: Vec<f64> = latency
        .iter()
        .map(|sample| *sample as f64 / 1000.0)
        .collect();

    if native {
        latency.clear();

        for frame in &frames {
            let pts = number(frame, "pts")?;
            let index = commits.partition_point(|commit| *commit <= pts);
            let commit = index
                .checked_sub(1)
                .map(|index| commits[index])
                .ok_or("missing surface commits before timed capture")?;
            latency.push(number(frame, "wake")? - commit);
        }
    }

    let damage = frames
        .iter()
        .map(|frame| damaged_share(frame, (width, height)))
        .sum::<f64>()
        / count as f64;
    // A repeated pts is the same composed frame delivered again.
    let repeats = frames
        .windows(2)
        .filter(|pair| pair[0].get("pts") == pair[1].get("pts"))
        .count();

    Ok(Measured {
        hop,
        cpu: cpu as f64 / count as f64 / 1000.0,
        damage,
        repeats,
        latency_ns: latency,
        cpu_ns_per_frame: (after.cpu_ns - before.cpu_ns + cpu) / count as i64,
        pss_kib,
        rss_kib,
        wakeups: after.voluntary - before.voluntary,
    })
}

/// Starts the test surface and waits until it has entered the output.
fn surface(sandbox: &mut Sandbox, content: &str, native: bool) -> Result<(u32, Receiver<String>)> {
    let environment = CONTENT
        .iter()
        .find(|(name, _)| *name == content)
        .map(|(_, env)| env.map(|(key, value)| (key, value.to_owned())))
        .ok_or_else(|| format!("unknown content {content}"))?;
    let tool = sandbox.bin.join("wm-bench").display().to_string();
    let mode = if native { "commits" } else { "animate" };
    let args = [tool.as_str(), "surface", mode];
    let surface = sandbox.command("surface", &args, &environment, Output::Pipe, Output::Log)?;
    let surface_pid = surface.id();
    let stdout = surface.stdout.take().ok_or("surface has no stdout")?;
    let (sender, lines) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout)
            .lines()
            .map_while(std::io::Result::ok)
        {
            if sender.send(line).is_err() {
                break;
            }
        }
    });

    loop {
        let line = lines
            .recv_timeout(TIMEOUT)
            .map_err(|_| "surface never entered")?;

        if line.contains("enter") {
            break;
        }
    }

    Ok((surface_pid, lines))
}
