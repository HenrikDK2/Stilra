//! Extra files a profile dump carries: resources, overhead, memory snapshot and identities.
use std::io::{
    Write, {self},
};

use stilra_trace::profile::{
    resources, {self},
};

/// Ring budget (MiB) when a capture cannot spill to disk; a full ring is reported to the owner.
const RING_MIB: usize = 64;
/// Mean live-heap sampling interval of a capture.
const HEAP_SAMPLE_KIB: usize = 512;

/// How every capture starts: heap sites on, and the whole window kept. Spilling to disk holds
/// the window with a few MiB of RAM; without it (switch off, or no usable state directory) the
/// rings hold the newest events and `lost_events` says when they overflow.
fn settings() -> profile::Settings {
    profile::Settings {
        ring_mib: Some(RING_MIB),
        spill: true,
        heap_sample_kib: Some(HEAP_SAMPLE_KIB),
    }
}

/// Start the trace recording and the wm-owned resource sampler together.
pub(super) fn start_recording() {
    stilra_sys::test_only!(stilra_sys::opt::set_profiling(true));
    wm_profile_report::gauges::scanout::reset();
    wm_profile_report::gauges::shm_routes::reset();
    profile::start_with(settings());
    resources::start();
    // The loop thread's policy and nice decide how late its wakes run; nice is offset by 20
    // so the unsigned arg holds negative values. Policy is `u64::MAX` when unreadable.
    profile::instant!(
        "loop-thread-policy",
        [
            stilra_sys::scheduling::current_policy().map_or(u64::MAX, u64::from),
            (i64::from(stilra_sys::scheduling::current_nice()) + 20) as u64,
            0,
            0
        ]
    );
}

pub(super) fn stop_recording() {
    resources::stop();
    profile::stop();
    stilra_sys_profiling::heap_profile::mark_window_end();
    stilra_sys::test_only!({
        stilra_sys::opt::set_profiling(false);
        stilra_log::info!("opt", "{}", wm_profile_report_api::opt::live_table("wm"));
    });
}

/// `profiler.json`: what the profiler itself costs.
/// `rings` is `profile::ring_bytes()`, read on the control thread that owns private lanes.
pub(super) fn overhead(
    snapshot: &CaptureGauges,
    samples: &[(i64, u64)],
    out: &mut impl Write,
    rings: (usize, usize, usize),
    loop_block_ns: u64,
    owner: &wm_profile_report::frames::gauges::Gauges,
) -> io::Result<()> {
    let cost = resources::overhead();
    let (reserved, resident, occupied) = rings;

    let percent = if cost.elapsed_ns == 0 {
        0.0
    } else {
        100.0 * cost.cpu_ns as f64 / cost.elapsed_ns as f64
    };

    write!(
        out,
        concat!(
            r#"{{"resource_sampler":{{"hz":{},"window_s":{},"ticks":{},"rows":{},"#,
            r#""cpu_ns":{},"elapsed_ns":{},"cpu_percent":{:.4},"#,
            r#""heavy_ticks":{},"heavy_cpu_ns":{},"light_cpu_ns":{},"#,
            r#""ring_bytes_reserved":{},"ring_bytes_resident":{}}},"#,
            r#""trace_rings":{{"reserved_bytes":{},"#,
            r#""resident_bytes":{},"occupied_bytes":{},"#,
            r#""overwritten":{}}},"loop_block_ns":{}"#,
        ),
        cost.hz,
        resources::WINDOW_S,
        cost.ticks,
        cost.rows,
        cost.cpu_ns,
        cost.elapsed_ns,
        percent,
        cost.heavy_ticks,
        cost.heavy_cpu_ns,
        cost.light_cpu_ns,
        cost.ring_reserved,
        cost.ring_resident,
        reserved,
        resident,
        occupied,
        snapshot.overwritten,
        loop_block_ns
    )?;
    gauges(out, snapshot, samples)?;
    opt_switches(out)?;
    owner.write(out)?;
    writeln!(out, "}}")
}

use wm_profile_report::gauges::{cpu_sampler, scanout, shm_routes, vram};

pub(super) struct CaptureGauges {
    overwritten: usize,
    scanout: scanout::Counts,
    routes: Vec<(shm_routes::Key, u64)>,
}

pub(super) fn capture_gauges(overwritten: usize) -> CaptureGauges {
    CaptureGauges {
        overwritten,
        scanout: scanout::read(),
        routes: shm_routes::rows(),
    }
}

fn gauges(
    out: &mut impl Write,
    snapshot: &CaptureGauges,
    samples: &[(i64, u64)],
) -> io::Result<()> {
    out.write_all(b",")?;
    let mut sim = Vec::new();
    stilra_sys_vulkan::vk::write_memory_gauges(&mut sim)?;
    vram::write_with_sim(out, samples, &[], &sim)?;
    out.write_all(b",")?;
    scanout::write(out, snapshot.scanout)?;
    out.write_all(b",")?;
    shm_routes::write(out, &snapshot.routes)?;
    out.write_all(b",")?;
    cpu_sampler::write(out, profile::cpu_stats().as_ref())
}

/// `,"opt_switches":[...]`: each `opt!` site entered so far with its state, gate hits and
/// `opt_active!` counts, so comparisons can say "not exercised". Test-switch builds only.
fn opt_switches(out: &mut impl Write) -> io::Result<()> {
    if stilra_sys::test_switch::ENABLED {
        out.write_all(b",")?;
        profile::opt_switches::write_array(out)?;
    }
    Ok(())
}
