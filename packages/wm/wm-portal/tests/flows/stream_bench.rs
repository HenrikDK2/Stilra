//! Portal stream path cost: wm `ready` to the consumer signal, portal CPU
//! per frame, then idle wakeups and PSS of a static share. Ignored; run by
//! `just bench capture`.
use crate::support::{
    Flow,
    pipewire::DaemonOptions,
    screencast::{PICK_OUTPUT, Session},
    wm_capture::{Constraints, Rect},
    wm_frames::FrameSpec,
};

use std::{fs, time::Duration};
use stilra_sys::time::monotonic_ns;

const APP: &str = "com.discordapp.Discord";
const SIZES: [(u32, u32); 2] = [(1920, 1080), (5120, 1440)];
const WARMUP_FRAMES: usize = 10;
const MEASURED_FRAMES: usize = 120;
/// Static-share sample length; this sleep is allowed only in this bench.
const IDLE_SAMPLE: Duration = Duration::from_secs(1);

/// One table row.
struct StreamCost {
    hop_p50_us: f64,
    hop_p99_us: f64,
    cpu_us_per_frame: f64,
    idle_wakeups_per_second: u64,
    pss_mib: f64,
}

/// Damage of one frame: one full-frame rect, or three glyph-sized rects.
fn damage(pattern: &str, width: u32, height: u32) -> Vec<Rect> {
    match pattern {
        "full" => vec![Rect::new(0, 0, width, height)],
        _ => vec![
            Rect::new(100, 200, 16, 24),
            Rect::new(116, 200, 16, 24),
            Rect::new(132, 200, 16, 24),
        ],
    }
}

/// Sum of one field over every thread of `pid`.
fn sum_over_threads(pid: u32, read: impl Fn(&str) -> u64) -> u64 {
    fs::read_dir(format!("/proc/{pid}/task"))
        .unwrap()
        .map(|task| read(task.unwrap().path().to_str().unwrap()))
        .sum()
}

/// Nanoseconds the process spent on CPU (`schedstat` first field).
fn cpu_ns(pid: u32) -> u64 {
    sum_over_threads(pid, |task| {
        let schedstat = fs::read_to_string(format!("{task}/schedstat")).unwrap();

        schedstat
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap()
    })
}

/// Voluntary plus nonvoluntary context switches.
fn context_switches(pid: u32) -> u64 {
    sum_over_threads(pid, |task| {
        let status = fs::read_to_string(format!("{task}/status")).unwrap();

        status
            .lines()
            .filter(|line| line.contains("ctxt_switches:"))
            .map(|line| {
                line.split_whitespace()
                    .nth(1)
                    .unwrap()
                    .parse::<u64>()
                    .unwrap()
            })
            .sum()
    })
}

fn pss_kib(pid: u32) -> u64 {
    let rollup = fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).unwrap();
    let line = rollup
        .lines()
        .find(|line| line.starts_with("Pss:"))
        .unwrap();

    line.split_whitespace().nth(1).unwrap().parse().unwrap()
}

/// Waits until wm has an armed capture for the first session.
fn wait_armed(flow: &mut Flow) {
    flow.until(|flow| {
        !flow.wm.as_ref().unwrap().state.capture.sessions[0]
            .armed
            .is_empty()
    });
}

fn percentile_us(sorted_ns: &[u64], fraction: f64) -> f64 {
    let index = ((sorted_ns.len() - 1) as f64 * fraction).round() as usize;

    sorted_ns[index] as f64 / 1000.0
}

/// Shares one `width`x`height` output and measures the stream path.
fn measure(width: u32, height: u32, pattern: &str) -> StreamCost {
    let mut flow = Flow::new();
    let frontend = flow.frontend();

    flow.attach_wm();

    let config = &mut flow.wm().state.capture.config;

    config.outputs[0].width = width;
    config.outputs[0].height = height;
    config.constraints = Constraints {
        stream_width: width,
        stream_height: height,
        max_width: width,
        max_height: height,
    };

    flow.attach_pipewire(DaemonOptions::default());

    let portal = flow.start_portal(frontend, &[("WM_TEST_PORTAL_PICK", PICK_OUTPUT)]);
    let pid = flow.pid(portal);
    let started = Session::new(frontend, "s1", APP).share(&mut flow, 2, None);

    assert_eq!(started.code, 0);

    let stream = flow.pipewire_stream(0);
    let frame = FrameSpec {
        damage: damage(pattern, width, height),
        crop: Rect::new(0, 0, width, height),
        fill: 0xff20_4060,
    };

    let mut hops_ns = Vec::with_capacity(MEASURED_FRAMES);
    let mut cpu_start_ns = 0;

    for index in 0..WARMUP_FRAMES + MEASURED_FRAMES {
        if index == WARMUP_FRAMES {
            cpu_start_ns = cpu_ns(pid);
        }

        wait_armed(&mut flow);
        flow.wm().produce(0, frame.clone());

        // `produce` returns after flushing `ready` to the portal.
        let ready_ns = monotonic_ns();
        let received = flow.next_frame(stream);

        flow.pipewire().stream(stream).release();

        if index >= WARMUP_FRAMES {
            hops_ns.push(received.signal_time.saturating_sub(ready_ns));
        }
    }

    let cpu_us_per_frame = (cpu_ns(pid) - cpu_start_ns) as f64 / 1000.0 / MEASURED_FRAMES as f64;

    // Static share: a capture is armed and wm produces nothing.
    wait_armed(&mut flow);

    let switches_before = context_switches(pid);

    std::thread::sleep(IDLE_SAMPLE);

    let idle_wakeups_per_second = context_switches(pid) - switches_before;

    hops_ns.sort_unstable();

    StreamCost {
        hop_p50_us: percentile_us(&hops_ns, 0.50),
        hop_p99_us: percentile_us(&hops_ns, 0.99),
        cpu_us_per_frame,
        idle_wakeups_per_second,
        pss_mib: pss_kib(pid) as f64 / 1024.0,
    }
}

#[test]
#[ignore = "benchmark; run by `just bench capture`"]
fn stream_cost() {
    println!(
        "| Output | Damage | Hop p50 µs | Hop p99 µs | Portal CPU µs/frame \
         | Idle wakeups/s | Portal PSS MiB |"
    );
    println!("| --- | --- | ---: | ---: | ---: | ---: | ---: |");

    for (width, height) in SIZES {
        for pattern in ["full", "typing"] {
            let cost = measure(width, height, pattern);

            println!(
                "| {width}x{height} | {pattern} | {:.0} | {:.0} | {:.1} | {} | {:.1} |",
                cost.hop_p50_us,
                cost.hop_p99_us,
                cost.cpu_us_per_frame,
                cost.idle_wakeups_per_second,
                cost.pss_mib,
            );
        }
    }
}
