//! `bench-stress`: a short, heavy desktop session for agents to profile and optimize the
//! compositor. One private headless wm at the owner's output (5120x1440, scale 1.15, animations
//! on) gets ~100 windows over several workspaces: Firefox, Files, foot and `wm-bench` fillers
//! with scale-2 buffers (see `stress_load`). Then rounds of mouse focus sweeps, reorders, focus
//! moves, sends to other workspaces, layout, fullscreen and float toggles and drags.
//!
//! Lag metric: after every action a virtual-pointer motion is sent and its roundtrip timed;
//! a blocked compositor loop shows as a long roundtrip. The profile collector records the whole
//! run; its `report.md` (the owner's profile format) is kept under `--out` and its "At a glance"
//! section printed.

use crate::client::{Pipes, Proc};
use crate::collector::Collector;
use crate::common::{Result, finish};
use crate::proc::cpu_time;
use crate::session::Session;
use crate::slot;
use crate::stress_load::{Kind, Launcher, Mix};
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

const USAGE: &str = concat!(
    "usage: bench-stress BIN_DIR [--windows N] [--firefox N] [--files N] [--terminals N] ",
    "[--workspaces N] [--rounds N] [--size WxH] [--scale S] [--no-perf] [--out DIR]"
);
/// A roundtrip above this counts as a visible hitch (two frames at 120 Hz is 16.7 ms).
const HITCH_MS: f64 = 50.0;

struct Options {
    bin: PathBuf,
    mix: Mix,
    workspaces: usize,
    rounds: usize,
    size: String,
    scale: String,
    perf: bool,
    out: PathBuf,
}

fn parse(args: &[String]) -> Result<Options> {
    let bin = PathBuf::from(args.first().ok_or(USAGE)?);
    let mut options = Options {
        bin: bin
            .canonicalize()
            .map_err(|e| format!("{}: {e}", bin.display()))?,
        mix: Mix {
            windows: 100,
            firefox: 3,
            files: 4,
            terminals: 6,
        },
        workspaces: 5,
        rounds: 2,
        size: "5120x1440".into(),
        scale: "1.15".into(),
        perf: true,
        out: PathBuf::from(".target/stress"),
    };

    let mut rest = args[1..].iter();

    while let Some(flag) = rest.next() {
        if flag == "--no-perf" {
            options.perf = false;
            continue;
        }

        let value = rest
            .next()
            .ok_or_else(|| format!("{flag} needs a value\n{USAGE}"))?;
        let count = || value.parse::<usize>().map_err(|e| format!("{flag}: {e}"));

        match flag.as_str() {
            "--windows" => options.mix.windows = count()?,
            "--firefox" => options.mix.firefox = count()?,
            "--files" => options.mix.files = count()?,
            "--terminals" => options.mix.terminals = count()?,
            "--workspaces" => options.workspaces = count()?.clamp(1, 9),
            "--rounds" => options.rounds = count()?,
            "--size" => options.size = value.clone(),
            "--scale" => options.scale = value.clone(),
            "--out" => options.out = PathBuf::from(value),
            _ => return Err(format!("unknown flag {flag}\n{USAGE}")),
        }
    }

    Ok(options)
}

/// Keyboard stream and pointer injector, with the timed pointer roundtrips.
struct Input {
    keys: Proc,
    pointer: Proc,
    size: (i32, i32),
    at: (i32, i32),
    lags: Vec<f64>,
}

impl Input {
    fn start(session: &mut Session, bin: &Path, size: &str, scale: f64) -> Result<Self> {
        let (w, h) = size.split_once('x').ok_or("--size takes WxH")?;
        let parse = |v: &str| v.parse::<f64>().map_err(|e| e.to_string());
        // The pointer works in logical output pixels.
        let size = ((parse(w)? / scale) as i32, (parse(h)? / scale) as i32);
        let tool = bin.join("wm-bench");
        let piped = Pipes {
            stdin: true,
            stdout: true,
            stderr: false,
        };

        let mut keys = session.spawn(&tool, &["stream"], &[], piped)?;
        keys.wait_stdout("ready")?;
        let extent = vec![("WM_BENCH_SIZE".to_owned(), format!("{}x{}", size.0, size.1))];
        let mut pointer = session.spawn(&tool, &["pointer"], &extent, piped)?;
        pointer.wait_stdout("ready")?;

        Ok(Self {
            keys,
            pointer,
            size,
            at: (size.0 / 2, size.1 / 2),
            lags: Vec::new(),
        })
    }

    /// Move the pointer and time the compositor's roundtrip.
    fn point(&mut self, x: i32, y: i32) -> Result<()> {
        self.at = (x.clamp(0, self.size.0 - 1), y.clamp(0, self.size.1 - 1));
        let started = Instant::now();
        self.pointer
            .send(&format!("move {} {}\n", self.at.0, self.at.1))?;
        let mut line = String::new();
        let stdout = self.pointer.stdout.as_mut().ok_or("pointer stdout")?;

        if stdout.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            return Err("pointer injector exited (compositor gone?)".into());
        }

        self.lags.push(started.elapsed().as_secs_f64() * 1000.0);

        Ok(())
    }

    /// Press `combo`, let it act, then probe the loop with a one-pixel nudge.
    fn key(&mut self, combo: &str, settle_ms: u64) -> Result<()> {
        self.keys.send(&format!("{combo}\n"))?;
        std::thread::sleep(Duration::from_millis(settle_ms));
        let (x, y) = self.at;

        self.point(x + 1, y)
    }

    fn drag(&mut self, x: i32, y: i32) -> Result<()> {
        self.pointer.send(&format!("drag left {x} {y}\n"))?;
        let mut line = String::new();
        let stdout = self.pointer.stdout.as_mut().ok_or("pointer stdout")?;
        stdout.read_line(&mut line).map_err(|e| e.to_string())?;
        self.at = (x, y);

        Ok(())
    }
}

/// One phase's cost: wall time, compositor CPU and roundtrip lag.
struct Phase {
    name: &'static str,
    wall: f64,
    cpu: f64,
    lags: Vec<f64>,
}

impl Phase {
    fn row(&self) -> String {
        let mut lags = self.lags.clone();
        lags.sort_by(f64::total_cmp);
        let pick = |q: f64| lags.get(((lags.len() as f64 - 1.0) * q).round() as usize);
        let ms = |v: Option<&f64>| v.map_or("-".into(), |v| format!("{v:.1}"));
        let hitches = lags.iter().filter(|v| **v > HITCH_MS).count();

        format!(
            "| {} | {:.1} | {:.2} ({:.0}% core) | {} | {} | {} | {} | {hitches} |",
            self.name,
            self.wall,
            self.cpu,
            100.0 * self.cpu / self.wall.max(0.001),
            lags.len(),
            ms(pick(0.5)),
            ms(pick(0.95)),
            ms(lags.last()),
        )
    }
}

fn measure(
    name: &'static str,
    pid: u32,
    input: &mut Input,
    body: impl FnOnce(&mut Input) -> Result<()>,
) -> Result<Phase> {
    let (started, cpu) = (Instant::now(), cpu_time(pid)?);
    let before = input.lags.len();
    body(input)?;

    Ok(Phase {
        name,
        wall: started.elapsed().as_secs_f64(),
        cpu: (cpu_time(pid)? - cpu) as f64 / 1e9,
        lags: input.lags[before..].to_vec(),
    })
}

pub fn run(args: &[String]) -> ExitCode {
    finish(body(args))
}

fn body(args: &[String]) -> Result<()> {
    let options = parse(args)?;
    slot::claim()?;
    let scale: f64 = options.scale.parse().map_err(|e| format!("--scale: {e}"))?;
    let config = format!("output {{\n scale = {}\n}}\n", options.scale);
    let bin = &options.bin;
    let mut session = Session::start(bin, &["--size", &options.size], &[], Some(&config))?;
    let pid = session.wm_pid;
    let mut input = Input::start(&mut session, bin, &options.size, scale)?;
    let mut launcher = Launcher::new(&session, bin)?;
    let plan = options.mix.plan();
    let fillers = plan.iter().filter(|k| matches!(k, Kind::Filler(_))).count();
    println!(
        "bench-stress: {} windows ({} firefox, {} files, {} terminals, {fillers} fillers) on {} \
         workspaces, {} at scale {}",
        plan.len(),
        options.mix.firefox,
        options.mix.files,
        options.mix.terminals,
        options.workspaces,
        options.size,
        options.scale
    );
    let cli = Some(bin.join("stilra-profile"));
    // The collector zips through `stilra report`, a sibling of the compositor.
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut collector = Collector::start(&session, &[("PATH", &path)], options.perf, cli)?;
    let workspaces = options.workspaces;
    let mut phases = Vec::new();

    phases.push(measure("spawn", pid, &mut input, |input| {
        let mut shown = 0;

        for (index, kind) in plan.iter().enumerate() {
            let workspace = index * workspaces / plan.len() + 1;

            if workspace != shown {
                input.key(&format!("Super+{workspace}"), 250)?;
                shown = workspace;
            }

            launcher.launch(&mut session, *kind)?;
            input.point(input.at.0, input.at.1)?;
        }

        // Let the real apps finish starting and the last fillers map.
        std::thread::sleep(Duration::from_secs(4));

        Ok(())
    })?);

    phases.push(measure("actions", pid, &mut input, |input| {
        for round in 0..options.rounds {
            for workspace in 1..=workspaces {
                actions(input, workspace, workspaces, round)?;
            }
        }

        Ok(())
    })?);

    phases.push(measure("idle", pid, &mut input, |input| {
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(100));
            input.point(input.at.0, input.at.1)?;
        }

        Ok(())
    })?);

    collector.stop()?;
    println!("| phase | wall s | wm CPU s | probes | lag p50 ms | p95 | max | > {HITCH_MS} ms |");
    println!("|---|---:|---:|---:|---:|---:|---:|---:|");

    for phase in &phases {
        println!("{}", phase.row());
    }

    keep(&collector.folder, &options.out)
}

/// One workspace's share of a round: focus by mouse, reorder, move focus, send, layout,
/// fullscreen, float and drag.
fn actions(input: &mut Input, workspace: usize, workspaces: usize, round: usize) -> Result<()> {
    input.key(&format!("Super+{workspace}"), 260)?;
    let (w, h) = input.size;

    // Focus follows the mouse across a 8x3 grid of tiles.
    for row in 0..3 {
        for column in 0..8 {
            let x = w * (2 * column + 1) / 16;
            let y = h * (2 * row + 1) / 6;
            input.point(x, y)?;
            std::thread::sleep(Duration::from_millis(35));
        }
    }

    for step in 0..4 {
        let side = if (step + round).is_multiple_of(2) {
            "Left"
        } else {
            "Right"
        };
        input.key(&format!("Super+Shift+{side}"), 60)?;
        input.key(&format!("Super+{side}"), 40)?;
    }

    let target = workspace % workspaces + 1;
    input.key(&format!("Super+Shift+{target}"), 120)?;
    input.key("Super+Tab", 200)?;
    input.key("Super+Shift+Tab", 200)?;
    input.key("Super+F", 220)?;
    input.key("Super+F", 220)?;
    input.key("Super+T", 180)?;
    input.drag(w / 3, h / 3)?;
    input.drag(w * 2 / 3, h / 2)?;
    input.key("Super+T", 180)?;
    input.key("Super+Up", 40)?;

    input.key("Super+Down", 40)
}

/// Copy the capture folder under `out` and print its "At a glance" section.
fn keep(folder: &Path, out: &Path) -> Result<()> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let name = folder.file_name().ok_or("capture folder has no name")?;
    let kept = out.join(name);
    let status = Command::new("cp")
        .arg("-r")
        .arg(folder)
        .arg(&kept)
        .status()
        .map_err(|e| e.to_string())?;

    if !status.success() {
        return Err(format!("could not copy {}", folder.display()));
    }

    match crate::stress_spans::table(&kept, 10) {
        Ok(rows) => rows.iter().for_each(|row| println!("{row}")),
        Err(error) => println!("no span table: {error}"),
    }

    let report = kept.join("report.md");
    let text = std::fs::read_to_string(&report).unwrap_or_default();
    let glance: Vec<&str> = text
        .lines()
        .skip_while(|line| !line.starts_with("## At a glance"))
        .skip(1)
        .take_while(|line| !line.starts_with("## "))
        .filter(|line| !line.is_empty())
        .collect();
    println!("profile: {}", report.display());

    for line in glance {
        println!("{line}");
    }

    Ok(())
}
