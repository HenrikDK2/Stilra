//! Shared measurement loops for the step-driven benchmarks (tearing, planes).

use crate::client::Proc;
use crate::common::Result;
use crate::proc::{cpu_time, sample};
use crate::session::Session;
use std::time::{Duration, Instant};

/// Warm-up steps dropped before the measured ones.
pub const WARMUP: usize = 4;

/// Per-step results of driving a `wm-bench surface step` client.
pub struct Steps {
    /// Compositor CPU per step, microseconds, measured steps only.
    pub cpu_us: Vec<f64>,
    /// Wall time from the `next` request to the shown reply, microseconds, measured steps only.
    pub wall_us: Vec<f64>,
}

/// Send `count + WARMUP` `next` requests and record compositor CPU and round trip per step.
pub fn drive(session: &Session, client: &mut Proc, count: usize) -> Result<Steps> {
    let mut steps = Steps {
        cpu_us: Vec::new(),
        wall_us: Vec::new(),
    };

    for step in 0..count + WARMUP {
        let before = cpu_time(session.wm_pid)?;
        let start = Instant::now();
        client.send("next\n")?;
        client.wait_stdout("shown")?;
        let wall = start.elapsed().as_nanos() as f64 / 1000.0;
        let cpu = (cpu_time(session.wm_pid)? - before) as f64 / 1000.0;

        if step >= WARMUP {
            steps.cpu_us.push(cpu);
            steps.wall_us.push(wall);
        }
    }

    Ok(steps)
}

/// PSS after one second of idle and the voluntary context switches during that second.
pub fn idle_window(pid: u32) -> Result<(i64, i64)> {
    let before = sample(pid)?;
    std::thread::sleep(Duration::from_secs(1));
    let idle = sample(pid)?;

    Ok((idle.pss_kib, idle.voluntary - before.voluntary))
}
