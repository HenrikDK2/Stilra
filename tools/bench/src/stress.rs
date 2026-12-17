//! `bench-stress`: a short, heavy desktop session to profile and optimize the
//! compositor. One private headless wm at the owner's output (5120x1440, scale 1.15, animations
//! on) gets ~100 windows over several workspaces: Firefox, Files, foot and `wm-bench` fillers
//! with scale-2 buffers (see `stress_load`). Exercise cursor-only focus bursts, Super+W,
//! Dashboard and dock previews. Reverse layout animations under load, then sweep,
//! reorder, send, toggle and drag windows.
//!
//! Probe the mixed actions with timed pointer roundtrips. Dedicated keyboard trials and
//! no-input intervals avoid pointer nudges. Join their monotonic timestamps to the kept trace.

mod animation;
mod dbus;
mod desktop;
mod evidence;
mod firefox;
mod hidden;
pub(crate) mod instructions;
mod journey;
mod memory;
mod oom;
mod options;
mod peers;
mod phase;
mod profile_control;
mod scene;
mod services;
mod shell;
mod sizing;
pub mod startup;
#[cfg(test)]
mod tests;
mod workload;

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

#[cfg(test)]
use options::parse_on;
use options::{Mode, Options, parse};

/// Keyboard stream and pointer injector, with the timed pointer roundtrips.
struct Input {
    keys: Proc,
    pointer: Proc,
    size: (i32, i32),
    at: (i32, i32),
    lags: Vec<f64>,
    sent: Vec<u64>,
    memory: Option<memory::Context>,
    /// Processes besides the compositor whose use each phase reports.
    peers: peers::Peers,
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
            memory: None,
            peers: Vec::new(),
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
    if args.iter().any(|arg| arg == "--startup") {
        return startup::run(args);
    }

    let start = Instant::now();
    let killed = oom::kills();
    let result = body(args).map_err(|e| oom::explain(e, killed));
    let elapsed = start.elapsed().as_secs_f64();
    if let Ok(workload) = &result {
        println!(
            "bench-stress workload {:.2} s, elapsed {elapsed:.2} s including setup, desktop probes, profile and teardown",
            workload.as_secs_f64()
        );
    } else {
        eprintln!("bench-stress failed after {elapsed:.2} s");
    }
    finish(result.map(|_| ()))
}

fn body(args: &[String]) -> Result<Duration> {
    let options = parse(args)?;
    if let Some(note) = &options.sizing {
        println!("{note}");
    }
    slot::claim()?;
    if let Some(mask) = &options.opt {
        crate::env::set_opt(mask);
    }
    std::fs::create_dir_all(&options.out).map_err(|e| e.to_string())?;
    if options.mode == Mode::Hidden {
        return hidden::run(&options);
    }
    if options.mode == Mode::Journey {
        return journey::run(&options);
    }
    if options.mode == Mode::Focus {
        let start = Instant::now();
        firefox::run(&options)?;
        return Ok(start.elapsed());
    }
    if options.mode == Mode::Desktop {
        let start = Instant::now();
        desktop::run(&options.bin, &options.out, options.mix.terminals > 0)?;
        return Ok(start.elapsed());
    }
    let elapsed = mixed(&options)?;
    if options.rounds == 0 {
        println!("Spawn-only run excludes desktop and Firefox focus checks.");
        return Ok(elapsed);
    }
    if !options.probes {
        println!("Desktop and Firefox probes skipped by --no-probes.");
        return Ok(elapsed);
    }
    let desktop = desktop::run(&options.bin, &options.out, options.mix.terminals > 0);
    if options.mix.firefox > 0 {
        firefox::run(&options)?;
    } else {
        println!("Firefox pair excluded by --firefox 0.");
    }
    desktop?;
    Ok(elapsed)
}

fn mixed(options: &Options) -> Result<Duration> {
    let scale: f64 = options.scale.parse().map_err(|e| format!("--scale: {e}"))?;
    let mut config = format!("output {{\n scale = {}\n}}\n", options.scale);
    let mut env = Vec::new();
    if options.rounds > 0 {
        config.push_str("panel = on\n");
        env.extend([("WM_PANEL_MEASURE", "stress"), ("WM_TEST_ANIMATIONS", "on")]);
    }
    let bin = &options.bin;
    let (mut session, mut services) = services::session(options, &env, &config)?;
    let mut panel = (options.rounds > 0)
        .then(|| shell::Panel::start(&mut session))
        .transpose()?;
    let pid = session.wm_pid;
    let mut input = Input::start(&mut session, bin, &options.size, scale)?;
    input.peers = services::peers(pid, services.as_mut(), &mut session, bin)?;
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
    let mut collector = Collector::start(&session, &[], options.perf, cli)?.without_archive();
    input.memory = Some(memory::Context::new(pid, &session.path, &collector.folder));
    let counters = instructions::start(&options.out, pid, &input.peers);
    let capture = Instant::now();
    let mut missing = 0;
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

            let client = launcher.launch(&mut session, *kind)?;
            shell::pace(panel.as_mut(), client, *kind);
            input.point(input.at.0, input.at.1)?;
        }

        launcher.wait_for_fillers();
        if let Some(panel) = &mut panel {
            missing = panel.wait_for_windows(plan.len());
            // Start the pair from the left edge, including on centered ultrawide layouts.
            input.tap("Super+1", 250)?;
            input.tap("Super+Left", 100)?;
            input.tap("Super+Left", 100)?;
        } else {
            // The spawn-only comparison deliberately runs without the panel.
            std::thread::sleep(Duration::from_secs(4));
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
        workload::animations(pid, &mut input, options.rounds, &mut phases)?;
    }
    phases.push(workload::actions(
        pid,
        &mut input,
        workspaces,
        options.rounds,
    )?);

    if let Some(services) = services.as_mut() {
        services.quiet_notifications();
    }

    for (name, ms) in workload::no_input(options.rounds) {
        phases.push(measure(name, pid, &mut input, |_| {
            std::thread::sleep(Duration::from_millis(ms));
            Ok(())
        })?);
    }

    let workload = capture.elapsed();
    if let Some(counters) = counters {
        counters.stop(&options.out)?;
    }
    collector.stop()?;
    report(
        &collector.folder,
        &options.out,
        &phases,
        launcher.unconfirmed,
        missing,
    )?;
    Ok(workload)
}
