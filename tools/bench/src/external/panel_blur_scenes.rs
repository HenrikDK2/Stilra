//! The three scenarios of `bench-panel-blur`.

use super::panel_blur_frames::{Frame, compose_frames, millis, series, sum};
use super::panel_io::{Driver, Panel, metric, schedstat};
use super::panel_steps::driver;
use crate::client::{Pipes, Proc};
use crate::common::Result;
use crate::common::json::Json;
use crate::session::Session;
use crate::stage::public::{obj, text};
use std::fs;
use std::path::Path;
use std::time::Duration;

const HOVERS: usize = 100;
const ANIMATED_FRAMES: usize = 144;
const WARMUP_FRAMES: usize = 5;
const FADE: [&str; 8] = [
    "--order",
    "sorted",
    "--interval",
    "100ms",
    "--duration",
    "1200ms",
    "--transition",
    "fade",
];

/// What one scenario run needs.
pub struct Options {
    pub release: String,
    pub smoke: bool,
    pub size: Option<String>,
    pub scenario: Option<String>,
    pub renderer: String,
}

fn start_wallpaper(
    session: &mut Session,
    size: &str,
    release: &Path,
    slides: &[(&str, u32)],
    extra: &[&str],
) -> Result<Proc> {
    let folder = session.join("slides");
    fs::create_dir(&folder).map_err(|e| e.to_string())?;

    for (name, seed) in slides {
        let target = folder.join(name);
        session.run_tool(
            &[
                "wallpaper",
                size,
                &seed.to_string(),
                &target.display().to_string(),
            ],
            &[],
        )?;
    }

    let mut args = vec![
        "-i".to_owned(),
        folder.display().to_string(),
        "-m".to_owned(),
        "stretch".to_owned(),
    ];
    args.extend(extra.iter().map(|s| (*s).to_owned()));
    let vars = [
        ("WAYLAND_DEBUG".to_owned(), "1".to_owned()),
        (
            "XDG_CONFIG_HOME".to_owned(),
            session.join("wallpaper-config").display().to_string(),
        ),
    ];
    let pipes = Pipes {
        stdin: false,
        stdout: false,
        stderr: true,
    };

    let mut proc = session.spawn(&release.join("wallpaper"), &args, &vars, pipes)?;
    super::wait_re(
        proc.stderr.as_mut().ok_or("wallpaper stderr")?,
        r"wl_surface.*\.enter",
    )?;
    Ok(proc)
}

fn start_panel(session: &mut Session, release: &Path) -> Result<Panel> {
    let vars = [
        (
            "XDG_CACHE_HOME".to_owned(),
            session.join("cache").display().to_string(),
        ),
        ("WM_PANEL_MEASURE".to_owned(), "1".to_owned()),
    ];
    let pipes = Pipes {
        stdin: false,
        stdout: false,
        stderr: true,
    };

    let no_args: [&str; 0] = [];
    let proc = session.spawn(&release.join("panel"), &no_args, &vars, pipes)?;
    let mut panel = Panel { proc };
    panel.line("panel-frame-ready")?;

    Ok(panel)
}

/// Move the pointer over a rail cell and off it; one panel redraw per move.
fn hover(session: &mut Session, count: usize) -> Result<Driver> {
    let mut pointer = driver(session, "pointer")?;

    for index in 0..count {
        pointer.run(&format!("move {} 62", if index % 2 == 0 { 24 } else { 96 }))?;
    }

    Ok(pointer)
}

fn session_for(options: &Options, size: &str, extra: &[(&str, &str)]) -> Result<Session> {
    let mut env = vec![("WM_BENCH_SIZE", size), ("WM_BENCH_COMPOSE", "1")];
    env.extend_from_slice(extra);

    Session::start(
        Path::new(&options.release),
        &["--size", size, "--renderer", &options.renderer],
        &env,
        None,
    )
}

fn alive(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat"))
        .map(|text| {
            text.rsplit(')')
                .next()
                .is_some_and(|rest| !rest.trim_start().starts_with('Z'))
        })
        .unwrap_or(false)
}

pub fn static_background(options: &Options, size: &str) -> Result<Json> {
    let release = Path::new(&options.release);
    let mut session = session_for(options, size, &[])?;
    let _wallpaper = start_wallpaper(&mut session, size, release, &[("a.ppm", 29)], &[])?;
    let panel = start_panel(&mut session, release)?;
    let _pointer = hover(&mut session, if options.smoke { 2 } else { HOVERS })?;
    // Let the last hover frame finish (GPU fence, frame callback timer), so the sample counts
    // idle wakeups rather than that frame's tail.
    std::thread::sleep(Duration::from_secs(1));
    let before = schedstat(session.wm_pid)?.1;
    std::thread::sleep(Duration::from_secs(if options.smoke { 1 } else { 10 }));
    let wakes = schedstat(session.wm_pid)?.1 - before;
    let pss = metric(session.wm_pid, "Pss", "smaps_rollup")?;

    // Before finish: the panel exits once the compositor is gone.
    if !alive(panel.pid()) && !options.smoke {
        return Err("panel exited early".into());
    }

    let rows = session.finish()?;
    let frames = compose_frames(&rows, options.renderer == "vulkan");
    let built: Vec<usize> = (0..frames.len())
        .filter(|&at| frames[at].tiles > 0)
        .collect();
    let (cold, hovers) = match (built.first(), built.last()) {
        (Some(&first), Some(&last)) => (&frames[first..=last], &frames[last + 1..]),
        _ => (&frames[..0], &frames[..]),
    };

    Ok(obj(vec![
        ("size", text(size)),
        ("scenario", text("static background")),
        ("cold_frames", Json::Num(cold.len() as f64)),
        ("cold_compose_ms", millis(sum(cold, |f| f.compose))),
        ("cold_blur_ms", millis(sum(cold, |f| f.build))),
        ("cold_tiles", Json::Num(sum(cold, |f| f.tiles) as f64)),
        ("hover_tiles", Json::Num(sum(hovers, |f| f.tiles) as f64)),
        ("hover_compose_ns", series(hovers, |f| f.compose)),
        ("hover_record_ns", series(hovers, |f| f.record)),
        ("idle_wakes_per_10s", Json::Num(wakes as f64)),
        ("wm_pss_KiB", Json::Num(pss as f64)),
    ]))
}

/// A gated surface client drawing `count` frames; returns the compositor trace.
fn gated_frames(session: &mut Session, count: usize) -> Result<Vec<Vec<String>>> {
    let pipes = Pipes {
        stdin: true,
        stdout: true,
        stderr: false,
    };

    let mut client = session.bench_tool(&["surface", "gated", &count.to_string()], pipes)?;
    client.wait_stdout("enter")?;
    client.send("start\n")?;
    client.wait_stdout(&format!("{count} frames"))?;

    session.finish()
}

pub fn animated_background(options: &Options, size: &str) -> Result<Json> {
    let release = Path::new(&options.release);
    let count = if options.smoke { 12 } else { ANIMATED_FRAMES };
    let mut session = session_for(options, size, &[("WM_BENCH_CONTENT", "terminal")])?;
    let slides = [("a.ppm", 29), ("b.ppm", 30)];
    let _wallpaper = start_wallpaper(&mut session, size, release, &slides, &FADE)?;
    let _panel = start_panel(&mut session, release)?;
    let _pointer = hover(&mut session, 2)?;
    let rows = gated_frames(&mut session, count)?;
    let all = compose_frames(&rows, options.renderer == "vulkan");
    let frames: Vec<Frame> = all
        .into_iter()
        .filter(|f| f.mapped)
        .skip(WARMUP_FRAMES)
        .collect();
    let blurred: Vec<Frame> = frames.iter().filter(|f| f.tiles > 0).copied().collect();
    let per_frame = sum(&blurred, |f| f.tiles) as f64 / blurred.len().max(1) as f64;

    Ok(obj(vec![
        ("size", text(size)),
        ("scenario", text("fading wallpaper")),
        ("frames", Json::Num(frames.len() as f64)),
        ("blurred_frames", Json::Num(blurred.len() as f64)),
        ("compose_ns", series(&frames, |f| f.compose)),
        ("blur_tiles_per_blurred_frame", Json::Num(per_frame)),
        ("blur_build_ns", series(&blurred, |f| f.build)),
    ]))
}

/// A terminal updating one line per frame next to the rail: blur must not slow it.
pub fn window_beside_panel(options: &Options, size: &str) -> Result<Json> {
    let release = Path::new(&options.release);
    let count = if options.smoke { 12 } else { ANIMATED_FRAMES };
    let extra = [
        ("WM_BENCH_CONTENT", "terminal"),
        ("WM_BENCH_DAMAGE", "line"),
    ];
    let mut session = session_for(options, size, &extra)?;
    let _wallpaper = start_wallpaper(&mut session, size, release, &[("a.ppm", 29)], &[])?;
    let _panel = start_panel(&mut session, release)?;
    let _pointer = hover(&mut session, 2)?;
    let rows = gated_frames(&mut session, count)?;
    let all = compose_frames(&rows, options.renderer == "vulkan");
    let frames: Vec<Frame> = all
        .into_iter()
        .filter(|f| f.mapped)
        .skip(WARMUP_FRAMES)
        .collect();

    Ok(obj(vec![
        ("size", text(size)),
        ("scenario", text("window beside rail")),
        ("frames", Json::Num(frames.len() as f64)),
        ("compose_ns", series(&frames, |f| f.compose)),
        ("record_ns", series(&frames, |f| f.record)),
        ("blur_tiles", Json::Num(sum(&frames, |f| f.tiles) as f64)),
    ]))
}
