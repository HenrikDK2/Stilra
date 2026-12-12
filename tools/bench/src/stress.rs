//! `bench-stress`: a short, heavy desktop session for agents to profile and optimize the
//! compositor. One private headless wm at the owner's output (5120x1440, scale 1.15, animations
//! on) gets ~100 windows over several workspaces: Firefox, Files, foot and `wm-bench` fillers
//! with scale-2 buffers (see `stress_load`). Exercise cursor-only focus bursts, Super+W,
//! Dashboard and dock previews, then sweep, reorder, send, toggle and drag windows.
//!
//! Probe the mixed actions with timed pointer roundtrips. Dedicated keyboard trials and
//! no-input intervals avoid pointer nudges. Join their monotonic timestamps to the kept trace.

mod evidence;
mod phase;
mod shell;
#[cfg(test)]
mod tests;

use crate::client::{Pipes, Proc};
use crate::collector::Collector;
use crate::common::{Result, finish};
use crate::session::Session;
use crate::slot;
use crate::stress_load::{Kind, Launcher, Mix};
use phase::{Phase, measure, report};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

const USAGE: &str = concat!(
    "usage: bench-stress BIN_DIR [--windows N] [--firefox N] [--files N] [--terminals N] ",
    "[--workspaces N] [--rounds N] [--size WxH] [--scale S] [--no-perf] [--out DIR]"
);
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
    sent: Vec<u64>,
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
            sent: Vec::new(),
        })
    }

    /// Move the pointer and time the compositor's roundtrip.
    fn point(&mut self, x: i32, y: i32) -> Result<()> {
        let started = Instant::now();
        self.motion(x, y)?;
        self.lags.push(started.elapsed().as_secs_f64() * 1000.0);
        Ok(())
    }

    fn motion(&mut self, x: i32, y: i32) -> Result<u64> {
        self.at = (x.clamp(0, self.size.0 - 1), y.clamp(0, self.size.1 - 1));
        self.command(&format!("move {} {}", self.at.0, self.at.1))
    }

    /// The pointer stream acknowledges only after a compositor roundtrip.
    fn command(&mut self, command: &str) -> Result<u64> {
        self.pointer.send(&format!("{command}\n"))?;
        self.pointer
            .wait_stdout("")?
            .trim()
            .parse::<u64>()
            .map_err(|e| format!("pointer acknowledgement: {e}"))
    }

    /// Drain the stream even outside the trials so long runs cannot fill its pipe.
    fn tap(&mut self, combo: &str, interval_ms: u64) -> Result<()> {
        self.keys.send(&format!("{combo}\n"))?;
        let stamp = self.keys.wait_stdout("")?;
        self.sent.push(
            stamp
                .trim()
                .parse()
                .map_err(|e| format!("keyboard timestamp: {e}"))?,
        );
        std::thread::sleep(Duration::from_millis(interval_ms));
        Ok(())
    }

    /// Press `combo`, let it act, then probe the loop with a one-pixel nudge.
    fn key(&mut self, combo: &str, settle_ms: u64) -> Result<()> {
        self.tap(combo, settle_ms)?;
        let (x, y) = self.at;

        self.point(x + 1, y)
    }

    fn drag(&mut self, x: i32, y: i32) -> Result<()> {
        self.command(&format!("drag left {x} {y}"))?;
        self.point(x + self.size.0 / 8, y + self.size.1 / 8)?;
        self.command("button left up").map(|_| ())
    }
}

fn trials(pid: u32, input: &mut Input, workspaces: usize, phases: &mut Vec<Phase>) -> Result<()> {
    phases.push(measure("control", pid, input, |_| {
        std::thread::sleep(Duration::from_secs(1));
        Ok(())
    })?);
    phases.push(measure("focus A/B", pid, input, |input| {
        for _ in 0..6 {
            input.tap("Super+Right", 100)?;
            input.tap("Super+Left", 100)?;
        }
        Ok(())
    })?);
    if workspaces > 1 {
        phases.push(measure("workspace", pid, input, |input| {
            for _ in 0..3 {
                input.tap("Super+2", 160)?;
                input.tap("Super+1", 160)?;
            }
            Ok(())
        })?);
    }
    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    finish(body(args))
}

fn body(args: &[String]) -> Result<()> {
    let options = parse(args)?;
    slot::claim()?;
    let scale: f64 = options.scale.parse().map_err(|e| format!("--scale: {e}"))?;
    let mut config = format!("output {{\n scale = {}\n}}\n", options.scale);
    let mut env = Vec::new();
    if options.rounds > 0 {
        config.push_str("panel = on\n");
        env.extend([("WM_PANEL_MEASURE", "stress"), ("WM_TEST_ANIMATIONS", "on")]);
    }
    let bin = &options.bin;
    let mut session = Session::start(bin, &["--size", &options.size], &env, Some(&config))?;
    let mut panel = (options.rounds > 0)
        .then(|| shell::Panel::start(&mut session))
        .transpose()?;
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
                launcher.wait_for_fillers();
                input.key(&format!("Super+{workspace}"), 250)?;
                shown = workspace;
            }

            launcher.launch(&mut session, *kind)?;
            input.point(input.at.0, input.at.1)?;
        }

        launcher.wait_for_fillers();
        // Let the real apps finish starting.
        std::thread::sleep(Duration::from_secs(4));
        if options.rounds > 0 {
            // Start the pair from the left edge, including on centered ultrawide layouts.
            input.tap("Super+1", 250)?;
            input.tap("Super+Left", 100)?;
            input.tap("Super+Left", 100)?;
        }
        Ok(())
    })?);

    if let Some(panel) = &mut panel {
        trials(pid, &mut input, workspaces, &mut phases)?;
        panel.exercise(
            pid,
            &mut input,
            &mut phases,
            options.rounds,
            workspaces.min(plan.len()),
        )?;
    }
    phases.push(measure("actions", pid, &mut input, |input| {
        for round in 0..options.rounds {
            for workspace in 1..=workspaces {
                actions(input, workspace, workspaces, round)?;
            }
        }

        Ok(())
    })?);

    for (name, ms) in [("settle", 750), ("idle", 2000)] {
        phases.push(measure(name, pid, &mut input, |_| {
            std::thread::sleep(Duration::from_millis(ms));
            Ok(())
        })?);
    }

    collector.stop()?;
    report(
        &collector.folder,
        &options.out,
        &phases,
        launcher.unconfirmed,
    )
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
        input.point(if side == "Left" { w / 3 } else { w * 2 / 3 }, h / 2)?;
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
    input.point(w / 2, h / 4)?;
    input.point(w / 2, h * 3 / 4)
}
