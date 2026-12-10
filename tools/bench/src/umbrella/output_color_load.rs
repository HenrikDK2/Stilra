//! Damage workloads and the idle probe of the output color benchmark.

use super::flow::{Deadline, send_keys};
use crate::client::Pipes;
use crate::common::Result;
use crate::session::Session;
use crate::stage::resources::cpu_time;
use std::fs;
use std::path::Path;
use std::time::Duration;

const IDLE_RENDER_THREADS: usize = 4;
const IDLE_WINDOW: Duration = Duration::from_secs(2);
const WORKER_THREAD_PREFIX: &str = "wm-pixel-";
const IDLE_ALARM: u64 = 15;

fn gated() -> Pipes {
    Pipes {
        stdin: true,
        stdout: true,
        stderr: false,
    }
}

fn piped_out() -> Pipes {
    Pipes {
        stdin: false,
        stdout: true,
        stderr: false,
    }
}

/// One gated client commits full frames over the whole output; return the CPU at start.
pub fn run_full_damage(session: &mut Session, frames: usize) -> Result<i64> {
    let count = frames.to_string();
    let mut client = session.bench_tool(&["surface", "gated", &count], gated())?;
    client.wait_stdout("enter")?;
    send_keys(session, &["Super+F"])?;
    let start = cpu_time(session.wm_pid)?;
    client.send("start\n")?;
    client.wait_stdout(&format!("{frames} frames"))?;

    Ok(start)
}

/// Alternate focus between two still clients; return the CPU at start.
pub fn run_focus_damage(session: &mut Session, frames: usize) -> Result<i64> {
    let mut clients = Vec::new();

    for _ in 0..2 {
        let mut client = session.bench_tool(&["surface", "still"], piped_out())?;
        client.wait_stdout("enter")?;
        clients.push(client);
    }

    let start = cpu_time(session.wm_pid)?;

    for frame in 0..frames {
        send_keys(
            session,
            &[if frame % 2 == 0 {
                "Super+Right"
            } else {
                "Super+Left"
            }],
        )?;
        clients[frame % 2].wait_stdout("enter")?;
    }

    Ok(start)
}

/// CPU ns, context switches and pixel worker threads of the compositor.
fn idle_counters(pid: u32) -> Result<(i64, i64, usize)> {
    let mut switches = 0;
    let mut workers = 0;
    let tasks = fs::read_dir(format!("/proc/{pid}/task")).map_err(|e| e.to_string())?;

    for task in tasks.flatten() {
        let comm = fs::read_to_string(task.path().join("comm")).unwrap_or_default();
        workers += usize::from(comm.starts_with(WORKER_THREAD_PREFIX));
        let status = fs::read_to_string(task.path().join("status")).unwrap_or_default();

        for line in status.lines() {
            if line.starts_with("voluntary_ctxt_switches:")
                || line.starts_with("nonvoluntary_ctxt_switches:")
            {
                switches += line
                    .split_whitespace()
                    .nth(1)
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
            }
        }
    }

    Ok((cpu_time(pid)?, switches, workers))
}

/// CPU and switches of an idle HDR session with the render pool started.
pub fn idle(bin: &Path) -> Result<()> {
    let _deadline = Deadline::arm(IDLE_ALARM, "headless benchmark");
    let threads = IDLE_RENDER_THREADS.to_string();
    let args = ["--hdr", "on", "--render-threads", &threads];
    let mut session = Session::start(bin, &args, &[], Some(""))?;
    let (before, switches, workers) = idle_counters(session.wm_pid)?;
    std::thread::sleep(IDLE_WINDOW);
    let (after, end_switches, end_workers) = idle_counters(session.wm_pid)?;

    if workers != IDLE_RENDER_THREADS - 1 || end_workers != workers {
        return Err(format!("pixel workers {workers} then {end_workers}"));
    }

    println!(
        "idle HDR pool, {} s: {:.3} CPU ms, {} switches across all wm threads",
        IDLE_WINDOW.as_secs(),
        (after - before) as f64 / 1e6,
        end_switches - switches,
    );
    session.finish()?;

    Ok(())
}
