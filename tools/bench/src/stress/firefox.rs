//! Dedicated Firefox ↔ Task Manager pointer workload in an otherwise empty workspace.
mod evidence;
#[cfg(test)]
mod tests;

use self::evidence::Ticks;
use super::scene::{self, Scene};
use super::{
    Collector, Duration, Input, Instant, Mode, Options, Path, Phase, Pipes, Result, Session, phase,
};
use crate::clock::clock_ns;
use crate::stress_spans;
use std::fs;
use std::thread::sleep;

const MANAGER: &str = "stilra-task-manager";
const MOVES: usize = 32;
const INTERVAL: Duration = Duration::from_millis(32);
const CROSS: &str = "crossing";
const CONTROL: &str = "within Firefox";

#[derive(Debug, PartialEq)]
struct Pair {
    role: &'static str,
    firefox: i64,
    manager: i64,
    browser_x: i32,
    manager_x: i32,
    control_x: i32,
    y: i32,
}

// This fixture overrides only scale and panel. Mirror wm-core's default gap
// and 120th-pixel rounding without linking product code into the bench tool.
fn inner_gap(defaults: &str, scale: &str) -> Option<i64> {
    let block = defaults.split_once("gaps {")?.1.split_once('}')?.0;
    let gap = block.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "inner").then(|| value.trim().parse::<i32>().ok())?
    })?;
    let units = scale.parse::<f64>().ok()? * 120.;
    let rounded = units.round();
    if !(60.0..=480.0).contains(&rounded) || (rounded - units).abs() > 0.01 || gap < 0 {
        return None;
    }
    Some((i64::from(gap) * rounded as i64 + 60) / 120)
}

fn pair(scene: &Scene, gap: i64) -> Option<Pair> {
    let role = [
        "firefox",
        "firefox-esr",
        "firefox-default",
        "org.mozilla.firefox",
    ]
    .into_iter()
    .find(|name| scene.visible.contains_key(name))?;
    let firefox = scene.visible[role].0;
    let manager = scene.visible.get(MANAGER)?.0;
    if scene.windows.len() != 2 || firefox == manager || scene.popup.is_some() {
        return None;
    }
    let browser = scene.windows.get(&firefox)?;
    let task = scene.windows.get(&manager)?;
    if [browser, task]
        .iter()
        .any(|w| w.workspace != scene.workspace || w.floating || w.fullscreen)
    {
        return None;
    }
    let [left, y, width, height] = browser.rect;
    let [other, v, task_width, task_height] = task.rect;
    let top = y.max(v);
    let bottom = (y + height).min(v + task_height);
    // Stay clear of borders, with identical displacement for same-window motion.
    let inset = 24;
    if bottom - top < 2 * inset || width < 4 * inset || task_width < 2 * inset || gap < 0 {
        return None;
    }
    // Center on the gutter to preserve the same 48 px step in both trials.
    let (mid, direction) = if left + width + gap == other {
        (left + width + gap / 2, 1)
    } else if other + task_width + gap == left {
        (other + task_width + gap / 2, -1)
    } else {
        return None;
    };
    let a = mid - direction * inset;
    let b = mid + direction * inset;
    let control = 2 * a - b;
    let browser_range = left..left + width;
    if !browser_range.contains(&a)
        || !browser_range.contains(&control)
        || !(other..other + task_width).contains(&b)
    {
        return None;
    }
    Some(Pair {
        role,
        firefox,
        manager,
        browser_x: a as i32,
        manager_x: b as i32,
        control_x: control as i32,
        y: ((top + bottom) / 2) as i32,
    })
}

fn launch(session: &mut Session, bin: &Path) -> Result<[u32; 2]> {
    let pipes = Pipes {
        stdin: false,
        stdout: false,
        stderr: false,
    };
    let profile = session.join("firefox");
    fs::create_dir(&profile).map_err(|e| e.to_string())?;
    fs::write(
        profile.join("user.js"),
        "user_pref(\"browser.aboutwelcome.enabled\", false);\n\
         user_pref(\"browser.shell.checkDefaultBrowser\", false);\n",
    )
    .map_err(|e| e.to_string())?;
    let firefox = session.spawn(
        Path::new("firefox"),
        &[
            "--offline",
            "--new-instance",
            "--no-remote",
            "--profile",
            profile.to_str().ok_or("non-UTF8 Firefox profile path")?,
            "about:blank",
        ],
        &[("MOZ_ENABLE_WAYLAND".into(), "1".into())],
        pipes,
    )?;
    let manager = session.spawn(&bin.join(MANAGER), &[] as &[&str], &[], pipes)?;
    Ok([firefox.pid, manager.pid])
}

fn motion(input: &mut Input, pair: &Pair, target: i32) -> Result<()> {
    for x in [target, pair.browser_x].into_iter().cycle().take(MOVES) {
        let start = Instant::now();
        let sent = input.motion(x, pair.y)?;
        let reply = clock_ns()? as u64;
        input.sent.push(sent);
        input.lags.push(reply.saturating_sub(sent) as f64 / 1e6);
        sleep(INTERVAL.saturating_sub(start.elapsed()));
    }
    Ok(())
}

// Deadline termination exits the process. Publish an incomplete result before
// any blocking operations so an old successful replay cannot survive a stall.
fn progress(path: &Path, stage: &str) -> Result<()> {
    let line = format!("INCOMPLETE Firefox and Task Manager trial. Current stage: {stage}.\n");
    fs::write(path, line).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("Firefox and Task Manager: {stage}");
    Ok(())
}

fn capture(options: &Options, path: &Path, rows: &mut Vec<String>) -> Result<()> {
    progress(path, "launch and map")?;
    let gap = inner_gap(scene::defaults()?, &options.scale)
        .ok_or("invalid Firefox trial gap or scale")?;
    let config = format!("output {{\n scale = {}\n}}\npanel = on\n", options.scale);
    let mut session = Session::start(
        &options.bin,
        &["--size", &options.size],
        &[
            ("WM_TEST_STRESS", &scene::spec()?),
            ("WM_TEST_ANIMATIONS", "on"),
        ],
        Some(&config),
    )?;
    let mut log = session.wm_stderr.take().ok_or("missing compositor log")?;
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut log, &mut std::io::stderr());
    });
    // Scene rects are in canvas pixels. Set the virtual pointer's absolute
    // extent to the physical size too, including on fractional-scale outputs.
    let mut input = Input::start(&mut session, &options.bin, &options.size, 1.)?;
    let pids = launch(&mut session, &options.bin)?;
    // A cold browser in a software-emulated guest can take longer than the
    // normal stress budget. The focused replay still requires a real map.
    let timeout = Duration::from_secs(if options.mode == Mode::Focus { 45 } else { 8 });
    let scene = scene::wait_for(
        &session,
        "two adjacent Firefox and Task Manager tiles",
        timeout,
        |s| pair(s, gap).is_some(),
    )?;
    let targets = pair(&scene, gap).ok_or("two visible tiled applications required")?;
    // Wait out the 180 ms opening retile before aiming at the shared edge.
    sleep(Duration::from_millis(200));
    input.motion(targets.browser_x, targets.y)?;
    // Let the default 1.6 s focus hold + 150 ms fade finish.
    sleep(Duration::from_millis(1800));
    let ready = |s: &Scene| pair(s, gap).as_ref() == Some(&targets) && s.focus == targets.firefox;
    scene::wait(&session, "initial Firefox focus", ready)?;
    rows.push(format!(
        "{} at scale {}. Offline about:blank. {} surface {}, {} surface {}. \
        Canvas y {}, Firefox x {} to control x {} or Task Manager x {}.",
        options.size,
        options.scale,
        targets.role,
        targets.firefox,
        MANAGER,
        targets.manager,
        targets.y,
        targets.browser_x,
        targets.control_x,
        targets.manager_x
    ));
    progress(path, "start profile")?;
    let mut collector = Collector::start(
        &session,
        &[],
        options.perf,
        Some(options.bin.join("stilra-profile")),
        &options.out,
    )?
    .without_archive();
    let pid = session.wm_pid;
    let (phases, shares) = trials(pid, &mut input, &targets, path)?;
    progress(path, "stop profile and collect evidence")?;
    collector.stop()?;
    let kept = stress_spans::keep(&collector.folder, &options.out.join("firefox"))?;
    rows.push(format!("Profile and trace in {}.", kept.display()));
    progress(path, "verify app identities and trace")?;
    let final_scene = scene::wait(&session, "final scene", |_| true)?;
    if !ready(&final_scene) {
        return Err("app IDs, layout or final focus changed".into());
    }
    report(&kept, rows, &targets, pids, (&phases, &shares), pid)
}

fn trials(
    pid: u32,
    input: &mut Input,
    targets: &Pair,
    path: &Path,
) -> Result<(Vec<Phase>, Vec<Option<f64>>)> {
    let mut phases = Vec::new();
    let mut shares = Vec::new();
    for (name, target) in [
        ("stationary", None),
        (CONTROL, Some(targets.control_x)),
        (CROSS, Some(targets.manager_x)),
        ("settle", None),
    ] {
        progress(path, name)?;
        let mut share = None;
        phases.push(phase::measure(name, pid, input, |input| {
            let before = Ticks::read(pid);
            if let Some(x) = target {
                motion(input, targets, x)?;
            } else if name == "settle" {
                sleep(Duration::from_millis(2000));
            } else {
                sleep(INTERVAL * MOVES as u32);
            }
            share = before.and_then(|sample| Ticks::read(pid)?.since(sample));
            Ok(())
        })?);
        shares.push(share);
    }
    Ok((phases, shares))
}

fn report(
    kept: &Path,
    rows: &mut Vec<String>,
    targets: &Pair,
    pids: [u32; 2],
    trials: (&[Phase], &[Option<f64>]),
    pid: u32,
) -> Result<()> {
    let (phases, shares) = trials;
    let owners = fs::read_to_string(kept.join("surfaces.identity.json"))
        .map_err(|e| format!("missing surface identities: {e}"))?;
    if !evidence::owners_match(&crate::common::json::Json::parse(&owners)?, targets, pids) {
        return Err(format!(
            "surface owner mismatch for Firefox and Task Manager PIDs {pids:?}"
        ));
    }
    rows.push(format!(
        "Confirmed Firefox PID {} and Task Manager PID {}.",
        pids[0], pids[1]
    ));
    let trace = stress_spans::trace(kept)?;
    let events = trace.get("traceEvents").items();
    let complete = evidence::trace_covers(&trace, phases, pid) && phase::coverage(kept).is_ok();
    let valid = evidence::summary(rows, phases, shares, events, targets);
    let (diagnostics, frame_coverage) = phase::diagnostics(kept, phases, events);
    rows.extend(diagnostics);
    if !complete || !frame_coverage {
        return Err("WM trace missing, lossy or outside the measured interval".into());
    }
    if !valid {
        return Err("motion, dispatch or exact focus transitions incomplete".into());
    }
    Ok(())
}

pub(super) fn run(options: &Options) -> Result<()> {
    let mut rows = vec!["# Firefox and Task Manager pointer trial\n".into()];
    let path = options.out.join("firefox-focus.md");
    let limit = if options.mode == Mode::Focus { 240 } else { 90 };
    let _deadline =
        crate::deadline::Deadline::arm(limit, "Firefox and Task Manager trial incomplete");
    let result = capture(options, &path, &mut rows);
    rows.push(match &result {
        Ok(()) => "\nExact pair and pointer transitions confirmed.".into(),
        Err(reason) => format!("\nINCOMPLETE Firefox and Task Manager trial: {reason}"),
    });
    let report = rows.join("\n") + "\n";
    println!("{report}Firefox focus: {}", path.display());
    fs::write(&path, report).map_err(|e| format!("{}: {e}", path.display()))?;
    result
}
