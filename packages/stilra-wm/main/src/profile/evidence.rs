//! Extra files a profile dump carries: resources, overhead, memory snapshot and identities.
use crate::{State, capture::policy::Origin};
use std::io::{self, Write};

use stilra_trace::profile::resources;
use stilra_trace::profile::{self, json_string};
use wayland_server::Resource;

/// Ring budget (MiB) when a capture cannot spill to disk; a full ring is reported to the owner.
const RING_MIB: usize = 64;
/// Mean live-heap sampling interval of a capture.
const HEAP_SAMPLE_KIB: usize = 512;

/// How every capture starts: heap sites on, and the whole window kept. Spilling to disk holds
/// the window with a few MiB of RAM; without it (switch off, or no usable state directory) the
/// rings hold the newest events and `lost_events` says when they overflow.
fn settings() -> profile::Settings {
    // opt-switch: owner=lead since=2026-12-17
    let spill = stilra_sys::opt!("profile-capture-spill");

    if spill {
        stilra_sys::opt_active!("profile-capture-spill");
    }

    profile::Settings {
        ring_mib: spill.then_some(RING_MIB),
        spill,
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

/// Name the event-loop tokens `main` dispatches, so wakeup reports read as sources.
pub(super) fn name_wakeups() {
    use stilra_sys::event::name_wakeup;

    for (token, name) in [
        (1, "client accept"),
        (2, "wayland clients"),
        (3, "signals"),
        (5, "headless tick"),
        (6, "drm flip events"),
        (7, "repaint timer"),
        (crate::render::gpu::COMPLETE, "gpu complete"),
        (crate::render::gpu::lost::RETRY, "gpu retry timer"),
        (crate::render::gpu::CAPTURE, "gpu frame fence"),
        (crate::render::gpu::STAGING_IDLE, "gpu staging idle"),
        (crate::render::gpu::SHM_HOLD, "shm hold deadline"),
        (crate::render::gpu::HIDDEN_SNAPSHOT, "hidden snapshot"),
        (
            crate::render::frame_callbacks::overdue::TOKEN,
            "overdue frames",
        ),
        (crate::xwayland::WIRE, "xwayland wire"),
        (8, "config saved"),
        (10, "overlay timer"),
        (super::TOKEN, "profile control"),
        (super::BISECT_TIMER, "profile bisect timer"),
        (super::issue::TOKEN, "issue report"),
        (crate::commit::dmabuf::fence::TOKEN, "dma-buf fence"),
        (crate::commit::timing::TOKEN, "commit timing"),
        (crate::diagnostics::MAP_TIMEOUT, "map timeout"),
        (crate::commit::shm_warm::TOKEN, "shm pool release"),
        (crate::capture::TOKEN, "capture fence"),
        (crate::session::idle::TOKEN, "idle timer"),
        (crate::session::idle::SUPPLY_TOKEN, "power supply"),
        (crate::input::pointer::MOTION, "pointer motion coalescing"),
        (crate::config::RELOAD_TOKEN, "config reload"),
        (crate::render::night_light::TOKEN, "night light timer"),
        (crate::session::autostart::TOKEN, "autostart"),
    ] {
        name_wakeup(token, name);
    }
}

/// Publish live client pids so the resource sampler can cover them. Rate limited.
pub(super) fn publish_clients(state: &State) {
    if !profile::enabled() {
        return;
    }

    thread_local! {
        static LAST: std::cell::Cell<(u64, usize)> = const { std::cell::Cell::new((0, 0)) };
    }

    let now = stilra_sys::time::monotonic_ns();
    let (stamp, count) = LAST.get();

    // An idle compositor runs no loop iterations, so republish when surfaces come or go.
    if now.saturating_sub(stamp) < 1_000_000_000 && count == state.surfaces.len() {
        return;
    }

    LAST.set((now, state.surfaces.len()));
    let mut pids: Vec<u32> = state
        .surfaces
        .iter()
        .filter_map(|surface| {
            if surface.x.window.is_some() && surface.x.pid != 0 {
                return Some(surface.x.pid);
            }

            surface.obj.client()?.get_data::<Origin>()?.pid
        })
        .collect();
    pids.sort_unstable();
    pids.dedup();
    resources::set_clients(&pids);
}

fn role(surface: &crate::state::Surface) -> String {
    if surface.lock.is_some() {
        "lock".into()
    } else if surface.layer_shell.role.is_some() {
        format!("layer:{}", surface.layer_shell.namespace)
    } else if surface.window.toplevel.is_some() {
        "toplevel".into()
    } else if surface.popups.xdg.is_some() || surface.popups.input_method.is_some() {
        "popup".into()
    } else if surface.sub.is_some() {
        "subsurface".into()
    } else if surface.image.cursor_pixels.is_some() {
        "cursor".into()
    } else {
        "other".into()
    }
}

fn optional(out: &mut impl Write, value: Option<u64>) -> io::Result<()> {
    match value {
        Some(value) => write!(out, "{value}"),
        None => out.write_all(b"null"),
    }
}

/// Surface id to client type: the app id, else the owning executable, else the role.
pub(super) fn client_types(state: &State) -> std::collections::BTreeMap<u64, String> {
    state
        .surfaces
        .iter()
        .map(|surface| {
            let exe = surface
                .obj
                .client()
                .and_then(|client| client.get_data::<Origin>().map(|origin| origin.exe.clone()))
                .and_then(|exe| exe.rsplit('/').next().map(str::to_owned))
                .filter(|name| !name.is_empty());
            let app_id = surface
                .window
                .app_id
                .clone()
                .filter(|name| !name.is_empty());

            (
                u64::from(surface.id),
                app_id.or(exe).unwrap_or_else(|| role(surface)),
            )
        })
        .collect()
}

/// `surfaces.identity.json`: no titles, only role, app id and owning process.
pub(super) fn identities(out: &mut impl Write, state: &State) -> io::Result<()> {
    out.write_all(br#"{"surfaces":["#)?;

    for (index, surface) in state.surfaces.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        let origin = surface.obj.client().and_then(|client| {
            client
                .get_data::<Origin>()
                .map(|o| (o.pid, o.process_start_ticks, o.exe.clone()))
        });
        let (pid, ticks, exe) = origin.unwrap_or_default();

        let pid = if surface.x.window.is_some() && surface.x.pid != 0 {
            Some(surface.x.pid)
        } else {
            pid
        };
        write!(out, r#"{{"id":{},"app_id":"#, surface.id)?;
        let app_id = surface
            .window
            .app_id
            .as_deref()
            .filter(|name| !name.is_empty());

        match app_id {
            Some(name) => json_string(out, name)?,
            None => out.write_all(b"null")?,
        }

        out.write_all(br#","role":"#)?;
        json_string(out, &role(surface))?;
        out.write_all(br#","pid":"#)?;
        optional(out, pid.map(u64::from))?;
        out.write_all(br#","exe":"#)?;
        let base = exe.rsplit('/').next().filter(|name| !name.is_empty());

        match base {
            Some(name) => json_string(out, name)?,
            None => out.write_all(b"null")?,
        }

        out.write_all(br#","process_start_ticks":"#)?;
        optional(out, ticks)?;
        out.write_all(b"}")?;
    }

    out.write_all(b"]}\n")
}

pub(super) use super::memory::write_snapshot as memory_snapshot;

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
