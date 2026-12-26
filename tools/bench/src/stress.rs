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
mod fixtures;
mod hidden;
pub(crate) mod identity;
mod input;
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
mod sim_display;
mod sizing;
pub mod startup;
#[cfg(test)]
mod tests;
mod workload;

use crate::client::Pipes;
use crate::collector::Collector;
use crate::common::{Result, finish};
use crate::session::Session;
use crate::slot;
use crate::stress_load::{Kind, Launcher, Mix};
use phase::{Phase, measure, report};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use input::Input;
#[cfg(test)]
use options::parse_on;
use options::{Mode, Options, parse};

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
    let elapsed = run_options(&options)?;
    identity::write(&options)?;
    Ok(elapsed)
}

fn run_options(options: &Options) -> Result<Duration> {
    if options.mode == Mode::Hidden {
        return hidden::run(options);
    }
    if options.mode == Mode::Journey {
        return journey::run(options);
    }
    if options.mode == Mode::Focus {
        let start = Instant::now();
        firefox::run(options)?;
        return Ok(start.elapsed());
    }
    if options.mode == Mode::Desktop {
        let start = Instant::now();
        desktop::run(&options.bin, &options.out, options.mix.terminals > 0)?;
        return Ok(start.elapsed());
    }

    let elapsed = mixed(options)?;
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
        firefox::run(options)?;
    } else {
        println!("Firefox pair excluded by --firefox 0.");
    }
    desktop?;
    Ok(elapsed)
}

/// The phases without input, each recorded as a timer for the fixtures.
fn idle(pid: u32, input: &mut Input, rounds: usize, phases: &mut Vec<Phase>) -> Result<()> {
    for (name, ms) in workload::no_input(rounds) {
        if let Some(recorder) = &mut input.fixtures {
            recorder.sleep(name, ms);
        }
        phases.push(measure(name, pid, input, |_| {
            std::thread::sleep(Duration::from_millis(ms));
            Ok(())
        })?);
    }
    Ok(())
}

/// Print the stress plan header.
fn announce(options: &Options, plan: &[Kind], fillers: usize) {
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
}

/// Opens the planned windows over the workspaces. Returns how many the panel never showed.
fn spawn(
    plan: &[Kind],
    workspaces: usize,
    input: &mut Input,
    (launcher, session): (&mut Launcher, &mut Session),
    mut panel: Option<&mut shell::Panel>,
) -> Result<usize> {
    let mut shown = 0;

    for (index, kind) in plan.iter().enumerate() {
        let workspace = index * workspaces / plan.len() + 1;

        if workspace != shown {
            launcher.wait_for_fillers();
            input.key(&format!("Super+{workspace}"), 250)?;
            shown = workspace;
        }

        let client = launcher.launch(session, *kind)?;
        // One window at a time: tiles go to windows in the order they map. Side by side that
        // order changed with every run, and with it which client got the largest tile.
        launcher.wait_for_fillers();
        if let Some(recorder) = &mut input.fixtures {
            recorder.commit(index, *kind);
        }
        shell::pace(panel.as_deref_mut(), client, *kind);
        input.point(input.at.0, input.at.1)?;
    }

    launcher.wait_for_fillers();
    let Some(panel) = panel else {
        // The spawn-only comparison deliberately runs without the panel.
        std::thread::sleep(Duration::from_secs(4));
        return Ok(0);
    };
    let missing = panel.wait_for_windows(plan.len());
    // Start the pair from the left edge, including on centered ultrawide layouts.
    input.tap("Super+1", 250)?;
    input.tap("Super+Left", 100)?;
    input.tap("Super+Left", 100)?;
    Ok(missing)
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
    announce(options, &plan, fillers);
    let cli = Some(bin.join("stilra-profile"));
    let mut collector =
        Collector::start(&session, &[], options.perf, cli, &options.out)?.without_archive();
    input.memory = Some(memory::Context::new(pid, &session.path, &collector.folder));
    input.fixtures = options.fixtures.as_deref().map(fixtures::Recorder::new);
    let counters = instructions::start(&options.out, pid, &input.peers)?;
    let (capture, workspaces) = (Instant::now(), options.workspaces);
    let (mut missing, mut phases) = (0, Vec::new());

    phases.push(measure("spawn", pid, &mut input, |input| {
        missing = spawn(
            &plan,
            workspaces,
            input,
            (&mut launcher, &mut session),
            panel.as_mut(),
        )?;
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
        let mut rig = (&mut launcher, &mut session);
        workload::echo(pid, &mut input, &mut rig, options.rounds, &mut phases)?;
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

    idle(pid, &mut input, options.rounds, &mut phases)?;

    let workload = capture.elapsed();
    let instructions = counters.map_or(Ok(()), |counters| counters.stop(&collector.folder));
    let drivers = services
        .as_mut()
        .map_or(Ok(()), services::Services::finish_drivers);
    let stopped = collector.stop();
    let fixtures = input.fixtures.take().map_or(Ok(()), |recorder| {
        recorder.finish(launcher.folder(), options.workloads.panel_services)
    });
    let reported = report(
        &collector.folder,
        &options.out,
        &phases,
        launcher.unconfirmed,
        missing,
    );
    let errors: Vec<_> = [instructions, drivers, stopped, fixtures, reported]
        .into_iter()
        .filter_map(std::result::Result::err)
        .collect();
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    Ok(workload)
}
