//! `dmabuf-gpu`: exercise the lavapipe dma-buf copier (flows) or measure it
//! (bench, tiled, profile). Port of scripts/fixtures/dmabuf-gpu.

use crate::client::{Pipes, Proc};
use crate::common::json::Json;
use crate::common::{Result, finish};
use crate::frame::{self, Ppm};
use crate::proc::cpu_time;
use crate::session::Session;
use crate::slot;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;

#[path = "dmabuf_gpu_profile.rs"]
mod profile;

type Env<'a> = &'a [(&'a str, &'a str)];

pub fn run(args: &[String]) -> ExitCode {
    finish(body(args))
}

fn body(args: &[String]) -> Result<()> {
    let usage = "usage: dmabuf-gpu BIN_DIR [bench|tiled|smoke-tiled|profile|smoke-profile]";
    let bin = Path::new(args.first().ok_or(usage)?)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let mode = args.get(1).map_or("", String::as_str);

    if matches!(mode, "profile" | "tiled") {
        slot::claim()?;
    }

    watchdog(if mode == "profile" { 120 } else { 20 });
    let env: Env = &[("VK_LOADER_LAYERS_DISABLE", "*")];

    match mode {
        "bench" => bench(&bin, env),
        "tiled" | "smoke-tiled" => {
            let sizes: &[&str] = if mode == "tiled" {
                &["1920x1080", "5120x1440"]
            } else {
                &["320x240"]
            };

            for size in sizes {
                for renderer in ["software", "vulkan"] {
                    tiled_bench(&bin, env, size, renderer)?;
                }
            }

            Ok(())
        }
        "smoke-profile" => profile::run(&bin, env, 320, 240),
        "profile" => {
            profile::run(&bin, env, 1920, 1080)?;
            profile::run(&bin, env, 5120, 1440)
        }
        "" => {
            let env: Env = &[
                ("VK_LOADER_LAYERS_DISABLE", "*"),
                ("WM_COPY_FLOW_NODE", "0"),
            ];
            pixels_and_disconnect(&bin, env)?;
            unavailable(&bin, env)
        }
        _ => Err(usage.into()),
    }
}

/// The Python script's SIGALRM: a hung flow fails instead of waiting forever.
fn watchdog(seconds: u64) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(seconds));
        eprintln!("GPU flow timed out");
        let _ = Command::new("pkill")
            .args(["-KILL", "-P", &std::process::id().to_string()])
            .status();
        std::process::exit(1);
    });
}

pub(super) fn client(
    session: &mut Session,
    mode: &str,
    extra: &[(String, String)],
) -> Result<Proc> {
    let pipes = Pipes {
        stdin: true,
        stdout: false,
        stderr: true,
    };

    session.spawn(&session.helper(), &["95", mode], extra, pipes)
}

pub(super) fn advance(proc: &mut Proc) -> Result<()> {
    proc.send("x")
}

/// One client step: wait for `gpu ready`, advance, return (commit to frame ms, wm CPU ms).
pub(super) fn frame(session: &Session, proc: &mut Proc) -> Result<(f64, f64)> {
    proc.wait_stderr("gpu ready")?;
    let before = cpu_time(session.wm_pid)?;
    advance(proc)?;
    let line = proc.wait_stderr("gpu frame")?;
    let cpu = (cpu_time(session.wm_pid)? - before) as f64 / 1e6;
    let wall = line
        .split_whitespace()
        .last()
        .and_then(|v| v.parse().ok())
        .ok_or(format!("bad frame line {line:?}"))?;

    Ok((wall, cpu))
}

pub(super) fn exited(proc: &Proc) -> Result<()> {
    match frame::wait_exit(proc.pid, Duration::from_secs(20))? {
        0 => Ok(()),
        status => Err(format!("client exited with status {status}")),
    }
}

pub(super) fn has(trace: &[Vec<String>], first: &str) -> bool {
    trace
        .iter()
        .any(|row| row.first().is_some_and(|v| v == first))
}

pub(super) fn copied(trace: &[Vec<String>]) -> Result<()> {
    if !trace
        .iter()
        .any(|row| row.iter().any(|v| v == "path=gpu-needed"))
    {
        return Err("trace lacks path=gpu-needed".into());
    }

    if has(trace, "dmabuf-copy-failed") {
        return Err("dmabuf-copy-failed in trace".into());
    }

    Ok(())
}

pub(super) fn dump(session: &Session) -> Result<Ppm> {
    frame::dump(session.wm_pid, &session.path.join("frame"))
}

/// Dump a 320x240 frame and check each `(x, y, rgb)`; returns nothing else.
fn pixels(session: &Session, samples: &[(usize, usize, [u8; 3])]) -> Result<()> {
    let ppm = dump(session)?;

    if (ppm.width, ppm.height) != (320, 240) {
        return Err(format!("frame is {}x{}", ppm.width, ppm.height));
    }

    for (x, y, color) in samples {
        let got = ppm.pixel(*x, *y)?;

        if got != *color {
            return Err(format!("pixel {x},{y} is {got:?}, expected {color:?}"));
        }
    }

    Ok(())
}

fn bench(bin: &Path, env: Env) -> Result<()> {
    let mut s = Session::start(bin, &["--size", "5120x1440"], env, None)?;
    let mut p = client(&mut s, "dma-gpu-bench", &[])?;
    let (wall, cpu) = frame(&s, &mut p)?;
    advance(&mut p)?;
    exited(&p)?;
    copied(&s.finish()?)?;
    println!("5120x1440 commit→frame {wall:.3} ms, wm CPU {cpu:.3} ms");

    Ok(())
}

/// Tiled client dma-bufs on the render node: Vulkan samples them, software copies.
fn tiled_bench(bin: &Path, env: Env, size: &str, renderer: &str) -> Result<()> {
    let (width, height) = size.split_once('x').ok_or("size")?;
    let mut all = env.to_vec();
    all.extend([("WM_COPY_WIDTH", width), ("WM_COPY_HEIGHT", height)]);
    let mut s = Session::start(bin, &["--size", size, "--renderer", renderer], &all, None)?;
    let mut p = client(&mut s, "dma-gpu-sampled", &[])?;
    let mut samples = Vec::new();

    // First buffer imported, second imported, first reused.
    for _ in 0..3 {
        samples.push(frame(&s, &mut p)?);
    }

    advance(&mut p)?;
    exited(&p)?;
    let trace = s.finish()?;
    let textured = has(&trace, "dmabuf-gpu-texture");
    let copy = has(&trace, "dmabuf-import");

    if (textured, copy) != (renderer == "vulkan", renderer == "software") {
        return Err(format!(
            "{size} {renderer}: textured={textured} copied={copy}"
        ));
    }

    let rows: Vec<String> = samples
        .iter()
        .map(|(wall, cpu)| format!("{wall:.3} ms CPU {cpu:.3} ms"))
        .collect();
    println!(
        "{size} tiled {renderer} commit→frame [new, new, reused]: {}",
        rows.join(", ")
    );

    Ok(())
}

/// A bin directory whose `wm` runs `lines` of shell first, so that one variable reaches only
/// the compositor and not its clients.
struct WmWrapper(PathBuf);

impl WmWrapper {
    fn new(bin: &Path, lines: &str) -> Result<Self> {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = std::env::temp_dir().join(format!("dmabuf-gpu-bin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

        for name in ["examples", "wm-bench"] {
            symlink(bin.join(name), dir.join(name)).map_err(|e| e.to_string())?;
        }

        let script = format!(
            "#!/bin/sh\n{lines}\nexec {} \"$@\"\n",
            bin.join("wm").display()
        );
        let wm = dir.join("wm");
        std::fs::write(&wm, script).map_err(|e| e.to_string())?;
        std::fs::set_permissions(&wm, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;

        Ok(Self(dir))
    }
}

impl Drop for WmWrapper {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pixels_and_disconnect(bin: &Path, env: Env) -> Result<()> {
    let (red, green) = ([255, 0, 0], [0, 255, 0]);
    // The compositor starts as a desktop session would; only the clients get the loader setting.
    let wrapper = WmWrapper::new(bin, "unset VK_LOADER_LAYERS_DISABLE")?;
    let mut s = Session::start(&wrapper.0, &[], env, None)?;
    let mut p = client(&mut s, "dma-gpu", &[])?;
    frame(&s, &mut p)?;
    pixels(&s, &[(16, 16, red), (315, 235, red)])?;
    advance(&mut p)?;
    frame(&s, &mut p)?;
    pixels(&s, &[(12, 12, green), (13, 12, red)])?;
    advance(&mut p)?;
    frame(&s, &mut p)?;
    pixels(&s, &[(16, 16, green)])?;
    advance(&mut p)?;
    exited(&p)?;
    pixels(&s, &[])?;
    let wm = s.wm_pid;
    let descriptors = move || std::fs::read_dir(format!("/proc/{wm}/fd")).map(Iterator::count);
    let base = descriptors().map_err(|e| e.to_string())?;
    let mut p = client(&mut s, "dma-gpu-disconnect", &[])?;
    p.wait_stderr("gpu ready")?;
    advance(&mut p)?;
    exited(&p)?;
    pixels(&s, &[])?;

    if descriptors().map_err(|e| e.to_string())? != base {
        return Err("compositor leaked descriptors after a client disconnect".into());
    }

    let trace = s.finish()?;
    copied(&trace)?;

    if !has(&trace, "dmabuf-copy-retired") {
        return Err("trace lacks dmabuf-copy-retired".into());
    }

    Ok(())
}

fn unavailable(bin: &Path, env: Env) -> Result<()> {
    // The compositor has no driver. The client still exports a real image.
    let wrapper = WmWrapper::new(bin, "export VK_DRIVER_FILES=/missing-flow-driver.json")?;
    let mut s = Session::start(&wrapper.0, &[], env, None)?;
    let mut p = client(&mut s, "dma-gpu", &[])?;
    frame(&s, &mut p)?;
    pixels(&s, &[(16, 16, [0, 0, 0])])?;
    frame::signal(p.pid, "KILL")?;
    let trace = s.finish()?;

    if !has(&trace, "dmabuf-copy-failed") {
        return Err("trace lacks dmabuf-copy-failed".into());
    }

    Ok(())
}

/// Used by the profile mode: JSON of the collector's report.
pub(super) fn costly_readback(report: &Path) -> Result<(i64, i64)> {
    let text = std::fs::read_to_string(report).map_err(|e| format!("{}: {e}", report.display()))?;
    let json = Json::parse(&text)?;

    json.get("costly_clients")
        .items()
        .iter()
        .find(|row| {
            row.get("warnings")
                .items()
                .iter()
                .any(|w| w.as_str() == Some("readback"))
        })
        .map(|row| {
            let id = row.get("surface_id").as_f64().unwrap_or(0.0) as i64;
            let count = row.get("counts").get("readback").as_f64().unwrap_or(0.0) as i64;

            (id, count)
        })
        .ok_or_else(|| "no costly client with a readback warning".into())
}
