//! `bench-pixel-ledger`: gate that the memory snapshot reports pixel copies that exist, once,
//! at resident size (port of scripts/bench/bench-pixel-ledger).
//!
//! Owner profile 20261209T201907Z (F3, F4, F5): HDR on, scale 1.15, Vulkan: the wallpaper was
//! reported held 2x, dma-buf surfaces 64.4 MiB of fallback images, and the `stilra:pixels`
//! gauges 74.5 % above kernel PSS. Each case runs a 5120x1440 Vulkan session with a wallpaper
//! and, where /dev/udmabuf exists, a sampled dma-buf subsurface, then reads the dump snapshot.
//! Fails when a gauge holds more than 1 MiB, a surface has more than one holder, or the
//! gap is outside the ledger limit. `--base DIR` runs that directory's wm first.

mod reconcile;

use crate::capture::Capture;
use crate::client::Pipes;
use crate::common::Result;
use crate::common::json::Json;
use crate::session::Session;
use reconcile::{Ledger, reconcile};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;

const SIZE: &str = "5120x1440";
const LIMIT_MIB: f64 = 1.0;
const MIB: f64 = 1_048_576.0;
const SETTLE: Duration = Duration::from_secs(3);
const GAUGES: [&str; 2] = ["Surface pixel copy", "Surface DMA-BUF fallback image"];

fn udmabuf_available() -> bool {
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/udmabuf")
        .is_ok()
}

/// Gauge MiB, the most holders of one surface and the ledger of the dump snapshot.
fn read(directory: &Path) -> Result<([f64; 2], usize, Ledger)> {
    let path = directory.join("memory.snapshot.json");
    let snapshot =
        Json::parse(&fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?)?;
    let mut totals = [0.0; 2];

    for row in snapshot.get("categories").items() {
        let name = row.get("name").as_str().unwrap_or("");
        let name = name.strip_prefix("memory:").unwrap_or(name);

        if let Some(at) = GAUGES.iter().position(|g| *g == name) {
            totals[at] += row.get("bytes").as_f64().unwrap_or(0.0) / MIB;
        }
    }

    let holders = snapshot
        .get("surfaces")
        .items()
        .iter()
        .map(|row| row.get("holders").items().len())
        .max()
        .unwrap_or(0);
    let ledger = reconcile(&snapshot).ok_or("snapshot has no kernel pixel classes")?;

    Ok((totals, holders, ledger))
}

/// Read lines until `needle` appears, then keep draining so the client never blocks on a full pipe.
fn drain_after(mut stream: impl BufRead + Send + 'static, needle: Option<&str>) -> Result<()> {
    if let Some(needle) = needle {
        crate::client::wait_line(&mut stream, needle)?;
    }

    std::thread::spawn(move || {
        let mut sink = Vec::new();

        while stream.read_until(b'\n', &mut sink).is_ok_and(|n| n > 0) {
            sink.clear();
        }
    });

    Ok(())
}

fn measure(
    mode: &str,
    scale: &str,
    bin: &Path,
    wm_dir: &Path,
    profiles: &Path,
) -> Result<([f64; 2], usize, Ledger)> {
    let name = wm_dir
        .file_name()
        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
    let directory = profiles.join(format!("{name}-{mode}-{scale}"));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let profile = fs::canonicalize(&directory).map_err(|e| e.to_string())?;
    let mut args = vec!["--size", SIZE, "--renderer", "vulkan", "--refresh", "120"];

    if mode == "hdr" {
        args.extend(["--hdr", "on"]);
    }

    let profile_text = profile.display().to_string();
    let env = [
        ("WM_VK_RENDER_NODE", "0"),
        ("WM_PROFILE", profile_text.as_str()),
        ("STILRA_PROFILE", "1"),
    ];
    let config = format!("output {{\n scale = {scale}\n}}\n");
    let mut session = Session::start(wm_dir, &args, &env, Some(&config))?;
    let image = session.path.join("wallpaper.ppm");
    let status = Command::new(bin.join("wm-bench"))
        .args(["wallpaper", SIZE, "29"])
        .arg(&image)
        .status()
        .map_err(|e| format!("wm-bench: {e}"))?;

    if !status.success() {
        return Err(format!("wm-bench wallpaper failed: {status}"));
    }

    let pid = session.wm_pid;
    let mut capture = Capture::start(&mut session, bin, pid, None)?;
    let config_home = session.path.join("wallpaper-config").display().to_string();
    let wallpaper_args = ["-i", &image.display().to_string(), "-m", "stretch"].map(str::to_owned);
    let extra = [
        ("WAYLAND_DEBUG".to_owned(), "1".to_owned()),
        ("XDG_CONFIG_HOME".to_owned(), config_home),
    ];
    let pipes = Pipes {
        stdin: false,
        stdout: false,
        stderr: true,
    };

    let mut wallpaper = session.spawn(&bin.join("wallpaper"), &wallpaper_args, &extra, pipes)?;
    let mut stderr = wallpaper.stderr.take().ok_or("wallpaper stderr")?;
    wait_entered(&mut stderr)?;
    drain_after(stderr, None)?;

    if udmabuf_available() {
        // Animating udmabuf subsurface under a udmabuf parent: every frame samples dmabufs.
        let extra = [
            ("WM_BENCH_SIZE".to_owned(), "1280x720".to_owned()),
            ("WM_BENCH_BUFFER".to_owned(), "udmabuf".to_owned()),
        ];
        let pipes = Pipes {
            stdin: false,
            stdout: true,
            stderr: false,
        };

        let mut client = session.spawn(
            &bin.join("wm-bench"),
            &["surface", "subsurface-frames", "desync"],
            &extra,
            pipes,
        )?;
        drain_after(
            client.stdout.take().ok_or("client stdout")?,
            Some("sub-callback"),
        )?;
    }

    std::thread::sleep(SETTLE + Duration::from_secs(1));
    let captured = capture.finish()?;
    session.finish()?;

    read(&captured)
}

/// Wait for the wallpaper's `wl_surface ... .enter` debug line.
fn wait_entered(stderr: &mut BufReader<std::process::ChildStderr>) -> Result<()> {
    let pattern = regex_lite::Regex::new(r"wl_surface.*\.enter").map_err(|e| e.to_string())?;
    let mut line = String::new();

    loop {
        line.clear();

        if stderr.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            return Err("wallpaper exited before entering an output".into());
        }

        if pattern.is_match(&line) {
            return Ok(());
        }
    }
}

fn option<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|at| args.get(at + 1))
        .map(String::as_str)
}

fn gate(args: &[String]) -> Result<bool> {
    let bin = PathBuf::from(args.first().ok_or(
        "usage: bench-pixel-ledger BIN_DIR [--base DIR] [--modes sdr,hdr] [--scales 1,1.15]",
    )?);
    let bin = fs::canonicalize(&bin).map_err(|e| format!("{}: {e}", bin.display()))?;
    let rest = &args[1..];
    let modes: Vec<&str> = option(rest, "--modes")
        .unwrap_or("sdr,hdr")
        .split(',')
        .collect();
    let scales: Vec<&str> = option(rest, "--scales")
        .unwrap_or("1,1.15")
        .split(',')
        .collect();
    let profiles = PathBuf::from(
        std::env::var("BENCH_IDLE_PROFILES")
            .unwrap_or_else(|_| ".target/bench-pixel-ledger".into()),
    );
    let mut builds = Vec::new();

    if let Some(base) = option(rest, "--base") {
        builds.push((
            "base",
            fs::canonicalize(base).map_err(|e| format!("{base}: {e}"))?,
        ));
    }

    builds.push(("candidate", bin.clone()));
    let mut failures = Vec::new();
    println!(
        "dma-buf client: {}",
        if udmabuf_available() {
            "yes"
        } else {
            "no /dev/udmabuf"
        }
    );
    println!("| build | mode | scale | pixel copy MiB | fallback MiB | holders | gauges/PSS MiB |");
    println!("|---|---|---|---:|---:|---:|---|");

    for (label, wm_dir) in &builds {
        for mode in &modes {
            for scale in &scales {
                let (totals, holders, ledger) = measure(mode, scale, &bin, wm_dir, &profiles)?;
                let (tracked, pss) = (
                    ledger.tracked_kib as f64 / 1024.0,
                    ledger.kernel_pss_kib as f64 / 1024.0,
                );
                let verdict = if ledger.within_limit { "ok" } else { "GAP" };
                let (copy, fallback) = (totals[0], totals[1]);
                println!(
                    "| {label} | {mode} | {scale} | {copy:.1} | {fallback:.1} | {holders} | \
                     {tracked:.1}/{pss:.1} {verdict} |"
                );

                if *label != "candidate" {
                    continue;
                }

                let case = format!("{mode} scale {scale}");
                failures.extend(
                    GAUGES
                        .iter()
                        .zip(totals)
                        .filter(|(_, mib)| *mib > LIMIT_MIB)
                        .map(|(name, mib)| format!("{case}: {name} {mib:.1} MiB")),
                );

                if holders > 1 {
                    failures.push(format!(
                        "{case}: a surface is reported with {holders} holders"
                    ));
                }

                if !ledger.within_limit {
                    failures.push(format!(
                        "{case}: gauges {tracked:.1} MiB, kernel PSS {pss:.1} MiB"
                    ));
                }
            }
        }
    }

    for failure in &failures {
        println!("FAIL {failure}");
    }

    Ok(failures.is_empty())
}

pub fn run(args: &[String]) -> ExitCode {
    match gate(args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
