//! Repeat a short desktop lifecycle while checking retained process resources
//! (port of bench_churn.py).

use super::churn_check::{Descriptors, WARMUP_CYCLES, changes, check_textures, report, settled};
use super::launch::{Io, Opts};
use super::lines::Kid;
use super::logtail::{LogTail, compositor_log};
use super::pointer::PointerClient;
use super::resources::{Edge, Window};
use super::session::Session;
use super::trace::clock_ns;
use super::{Ctx, Results};
use crate::common::Result;
use crate::common::json::Json;
use regex_lite::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

const APPLICATIONS: [(&str, &[&str]); 3] = [
    ("foot", &["foot", "/bin/sh"]),
    (
        "zenity",
        &[
            "zenity",
            "--text-info",
            "--editable",
            "--filename=/etc/os-release",
        ],
    ),
    ("kdialog", &["kdialog", "--inputbox", "Churn"]),
];
const MAX_CYCLES: usize = 8;
const SETTLE_FRAMES: usize = 48;
const FRAME_INTERVAL: Duration = Duration::from_millis(25);

struct Rig {
    log: LogTail,
    files: Kid,
    pointer: PointerClient,
    home: PathBuf,
    folder: PathBuf,
    config: PathBuf,
    env: Vec<(String, String)>,
    timeout: Duration,
}

fn text(line: &[u8]) -> String {
    String::from_utf8_lossy(line).into_owned()
}

/// Client identity of the first mapped window of `app` in the next log lines.
fn mapped(log: &mut LogTail, app: &str, timeout: Duration) -> Result<String> {
    let app_id = Regex::new(&format!(r#"(?i)app_id=Some\("(?:[^"]*\.)?{app}"\)"#))
        .map_err(|e| e.to_string())?;
    let client =
        Regex::new(r"client=Some\((InnerClientId \{[^}]+\})\)").map_err(|e| e.to_string())?;
    let end = Instant::now() + timeout;

    loop {
        let line = text(&log.next_line(end, &format!("{app} first map"))?);

        if line.contains("first map") && app_id.is_match(&line) {
            let found = client.captures(&line).and_then(|c| c.get(1));

            return found
                .map(|m| m.as_str().to_owned())
                .ok_or_else(|| format!("no client identity in {line}"));
        }
    }
}

fn disconnected(log: &mut LogTail, identity: &str, timeout: Duration) -> Result<()> {
    log.until(
        &[identity, "msg=client disconnected"],
        timeout,
        "client disconnect",
    )?;

    Ok(())
}

/// Wait for a child to exit within `timeout`.
fn wait_exit(kid: &mut Kid, timeout: Duration) -> Result<()> {
    let end = Instant::now() + timeout;

    loop {
        if kid.child.try_wait().map_err(|e| e.to_string())?.is_some() {
            return Ok(());
        }

        if Instant::now() > end {
            return Err(format!("{} did not exit", kid.name));
        }

        sleep(Duration::from_millis(1));
    }
}

fn files_event(rig: &mut Rig, parts: &[&str]) -> Result<()> {
    let end = Instant::now() + rig.timeout;
    let mut last = String::new();

    loop {
        let left = end.saturating_duration_since(Instant::now());
        let line = rig
            .files
            .receive(None, left)
            .map_err(|e| format!("Files did not emit {parts:?}; last event: {last} ({e})"))?;

        if parts.iter().all(|part| line.contains(part)) {
            return Ok(());
        }

        last = line;
    }
}

fn reload_scale(rig: &mut Rig, scale: &str) -> Result<()> {
    let pending = rig.config.with_extension("pending");
    fs::write(&pending, format!("output {{\n scale = {scale}\n}}\n")).map_err(|e| e.to_string())?;
    fs::rename(&pending, &rig.config).map_err(|e| e.to_string())?;
    let event = rig.log.until(
        &["configuration reload finished"],
        rig.timeout,
        "configuration reload",
    )?;

    if !text(&event).contains("result=\"ok\"") {
        return Err(format!("output reconfigure failed: {}", text(&event)));
    }

    Ok(())
}

/// grim uses the normal screencopy protocol. Wait for the full frame copy.
fn screenshot(session: &mut Session, rig: &mut Rig) -> Result<()> {
    let mut command = session.spawn(
        Path::new("grim"),
        &["-t", "ppm", "/dev/null"],
        &[],
        [Io::Null, Io::Log, Io::Log],
    )?;
    wait_exit(&mut command, rig.timeout)?;

    if !command.child.wait().map_err(|e| e.to_string())?.success() {
        return Err("grim failed".into());
    }

    disconnected(
        &mut rig.log,
        &format!("peer_pid=Some({})", command.pid()),
        rig.timeout,
    )
}

/// Resources once the cycle's caches went idle. The compositor frees an unused effect
/// image after 32 composed frames (sys-vulkan's effect pool), and an idle desktop
/// composes none, so whether a cycle's last effect image (8 MiB at 1080p) was still held
/// depended on how many frames the cycle happened to draw. Pointer motion composes
/// enough frames to expire it on every cycle alike.
fn settle(rig: &mut Rig, pids: &[u32]) -> Result<Vec<(Descriptors, i64)>> {
    for step in 0..SETTLE_FRAMES {
        rig.pointer
            .command(&format!("move {} 300", 900 + 2 * (step % 2)))?;
        sleep(FRAME_INTERVAL);
    }

    settled(pids)
}

fn cycle(session: &mut Session, rig: &mut Rig) -> Result<()> {
    for (app, command) in APPLICATIONS {
        let mut child = session.spawn(
            Path::new(command[0]),
            &command[1..],
            &rig.env.clone(),
            [Io::Null, Io::Log, Io::Log],
        )?;
        let client = mapped(&mut rig.log, app, rig.timeout)?;
        screenshot(session, rig)?;

        if app == "kdialog" {
            // Cover abrupt client disconnect as well as graceful toplevel close.
            let _ = Command::new("kill")
                .args(["-TERM", &child.pid().to_string()])
                .status();
        } else {
            session.send("Super+d")?;
        }

        wait_exit(&mut child, rig.timeout)?;
        disconnected(&mut rig.log, &format!("client={client}"), rig.timeout)?;
    }

    session.send("Super+2")?;
    reload_scale(rig, "1.25")?;
    screenshot(session, rig)?;
    session.send("Super+1")?;
    reload_scale(rig, "1")?;
    session.send("Home")?;
    session.send("Return")?;
    let folder = format!("path=\"{}\"", rig.folder.display());
    files_event(rig, &["files-listed ", &folder])?;
    session.send("Alt+Home")?;
    let home = format!("path=\"{}\"", rig.home.display());
    files_event(rig, &["files-listed ", &home])?;
    rig.pointer.command("move 600 113")?;
    rig.pointer.command("button right down")?;
    rig.pointer.command("button right up")?;
    files_event(rig, &["files-menu-ready"])?;
    session.send("Escape")?;
    files_event(rig, &["xdg_popup", ".destroy()"])?;

    screenshot(session, rig)
}

pub fn churn(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let config = PathBuf::from(
        ctx.var("WM_BENCH_CONFIG")
            .ok_or("WM_BENCH_CONFIG is not set")?,
    );
    let vulkan = ctx.var("WM_BENCH_RENDERER") == Some("vulkan");
    let mut opts = Opts::new(usize::from(vulkan));
    opts.wallpaper = false;
    let mut session = Session::start(ctx, opts)?;
    let home = session.path.join("browse");
    let folder = home.join("A");
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    fs::write(folder.join("file"), b"").map_err(|e| e.to_string())?;
    let env: Vec<(String, String)> = [
        ("HOME", home.display().to_string()),
        ("GDK_BACKEND", "wayland".into()),
        ("QT_QPA_PLATFORM", "wayland".into()),
    ]
    .map(|(name, value)| (name.to_owned(), value))
    .to_vec();
    let mut files_env = env.clone();
    files_env.push(("WM_FILES_TRACE".into(), "1".into()));
    files_env.push(("WAYLAND_DEBUG".into(), "client".into()));
    let program = ctx.exe.with_file_name("files");
    let args = [Path::new("--config"), &config, &home].map(|p| p.display().to_string());
    let files = session.spawn(&program, &args, &files_env, [Io::Null, Io::Pipe, Io::Merge])?;
    let state = session.env.iter().find(|(k, _)| k == "XDG_STATE_HOME");
    let state = state
        .map(|(_, v)| v.clone())
        .ok_or("session has no XDG_STATE_HOME")?;
    let mut log = LogTail::open(compositor_log(&state));
    mapped(&mut log, "files", ctx.timeout)?;
    let pointer = PointerClient::start(&mut session, ctx.timeout)?;
    let mut rig = Rig {
        log,
        files,
        pointer,
        home,
        folder,
        config,
        env,
        timeout: ctx.timeout,
    };

    let listed = format!("path=\"{}\"", rig.home.display());
    files_event(&mut rig, &["files-listed ", &listed])?;
    let (wm_pid, files_pid) = (session.wm.pid(), rig.files.pid());
    let mut samples: Vec<Vec<(Descriptors, i64)>> = vec![Vec::new(), Vec::new()];
    let mut ends = vec![clock_ns()?];
    let mut durations = Vec::new();
    let mut files_window = Window::new(false);

    for index in 0..WARMUP_CYCLES + count.min(MAX_CYCLES) {
        let before = clock_ns()?;
        cycle(&mut session, &mut rig)?;
        ends.push(clock_ns()?);

        if index >= WARMUP_CYCLES {
            durations.push((ends[ends.len() - 1] - before) as f64);
        }

        for (list, sample) in samples
            .iter_mut()
            .zip(settle(&mut rig, &[wm_pid, files_pid])?)
        {
            list.push(sample);
        }

        if index == WARMUP_CYCLES - 1 {
            let (added, removed) = changes(&samples[0][0].0, &samples[0][index].0);
            eprintln!("Churn wm warmup: added={added:?}, removed={removed:?}");
            ctx.observe(wm_pid, Edge::Start)?;
            files_window.sample(files_pid, Edge::Start, false)?;
        }
    }

    files_window.sample(files_pid, Edge::End, false)?;
    let trace = session
        .finish(ctx)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))?;

    if vulkan {
        check_textures(&trace, &ends)?;
    }

    for (name, usage) in ["wm", "Files"].iter().zip(&samples) {
        report(name, usage)?;
    }

    let metric = |key: &str| {
        files_window
            .metrics
            .iter()
            .find(|(name, _)| name == key)
            .and_then(|(_, value)| match value {
                Json::Num(number) => Some(format!("{number:.3}")),
                _ => None,
            })
            .unwrap_or_else(|| "n/a".to_owned())
    };

    eprintln!(
        "Churn Files: {} CPU ms/s, {} wakeups/s",
        metric("cpu_ms_per_s"),
        metric("wakeups_per_s")
    );

    Ok(vec![("Desktop churn cycle".into(), durations)])
}
