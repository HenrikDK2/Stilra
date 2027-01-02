//! Builds the fixture the way `run::run` boots a headless session, minus what an
//! in-process case must not touch: no listening socket, companions, portal, X11,
//! control socket, profiler, config watch, screensaver bus or autostart.

use super::{Fixture, Options, clock, fixture::Result, hdr, input};
use std::os::fd::AsFd;
use wayland_server::Display;
use wm::internals::config::startup::StartupState as _;
use wm::internals::input::input_devices::source::DeviceSourceState as _;
use wm::internals::output::hotplug::start_outputs;
use wm::internals::state::init::InitState as _;
use wm::internals::state::time_scale::TimeScaleState as _;
use wm_backend_display::start::Start as _;
use wm_core::config::Config;
use wm_idle::evaluate::IdleEvaluateState as _;
use wm_state::State;

const BACKEND: &str = "headless";

/// Names the boot step that failed: in-process blockers show up here first.
fn stage(what: &str, error: impl std::fmt::Display) -> Box<dyn std::error::Error> {
    format!("fixture boot: {what}: {error}").into()
}

/// Compositor cases share a per-process virtual clock and global statics, so each needs its
/// own process. Under `cargo test` several cases boot in one process and interfere; fail
/// loudly on the second boot instead. A single case run alone still works anywhere.
/// Lib unit tests are exempt (`stilra_unit::active`).
fn require_one_case_per_process() {
    static BOOTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    #[cfg(feature = "unit-tests")]
    if stilra_unit::active() {
        return;
    }

    // nextest gives every case its own process, so only other runners can stack cases here.
    if BOOTED.swap(true, std::sync::atomic::Ordering::SeqCst)
        && std::env::var_os("NEXTEST").is_none()
    {
        panic!(
            "compositor cases need one process each: run `cargo nextest run -p stilra-wm` \
             (or `just test-crates -p stilra-wm`), not `cargo test`"
        );
    }
}

pub(super) fn boot(options: Options) -> Result<Fixture> {
    require_one_case_per_process();
    clock::ensure_process_env()?;
    let clock = clock::Clock::open().map_err(|e| stage("open the virtual clock", e))?;
    let modifier = wm_core::keymap::Mods::SUPER;
    let signals =
        stilra_sys::event::Signals::with_shutdown_deadline(std::time::Duration::from_secs(2))
            .map_err(|e| stage("block signals", e))?;
    let mut config = Config::parse(&options.config, modifier)
        .map_err(|problems| format!("fixture config: {problems:?}"))
        .map_err(|e| stage("parse config", e))?;
    let mut kms_options = wm_kms::plan::Options::default();
    kms_options
        .configure(BACKEND, &config)
        .map_err(|e| stage("output options", e))?;

    let display = Display::new().map_err(|e| stage("create the display", e))?;
    let handle = display.handle();
    wm::internals::handlers::register(&handle, true, false)
        .map_err(|e| stage("register globals", e))?;

    let programs = wm_session::spawn::Programs::new(
        signals,
        String::new(),
        String::new(),
        "wm-fixture".into(),
        None,
        1,
        std::sync::Arc::new(wm_window::spawn::PortalPeer),
    )
    .map_err(|e| stage("programs", e))?;
    let mut s = State::new(
        options.size,
        programs,
        wm_trace_model::Trace::new(None, 1 << 12).map_err(|e| stage("trace", e))?,
        modifier.xkb(),
        std::mem::take(&mut config.layouts),
        wm::internals::handlers::pass::HOOKS,
    )
    .map_err(|e| stage("State::new", e))?;
    let refresh_mhz = (options.refresh * 1000) as i32;
    start_outputs(
        &mut s,
        &handle,
        refresh_mhz,
        options.outputs.max(1),
        &config,
        BACKEND,
    );
    let canvas = (s.w, s.h);
    wm_gpu_frame::lost::open_into(
        wm_gpu::options::Selection::Vulkan,
        &mut s,
        wm_gpu_frame::lost::Retry::default(),
        BACKEND,
        canvas,
        1,
    )
    .map_err(|e| stage("open Vulkan", e))?;
    s.shm.pool = wm_boot::args::pixel_pool(1).map_err(|e| stage("pixel pool", e))?;
    kms_options
        .start_planes(&mut s, None, None)
        .map_err(|e| stage("planes", e))?;
    s.direct.cpu_dmabuf = true;
    s.session.idle.suspend.enabled = false;
    s.consent.share.refresh_mhz = refresh_mhz as u32;
    s.set_time_scale(1);
    kms_options.start_color(&mut s, None, BACKEND);
    s.apply_startup_config(config, None)
        .map_err(|e| stage("apply config", e))?;

    let poll = s.sync.poll.clone();
    s.overlays
        .notice
        .watch(&poll, None)
        .map_err(|e| stage("notice watch", e))?;
    s.open_fake_input(&poll)
        .map_err(|e| stage("fake input", e))?;
    s.watch_timers(&poll)
        .map_err(|e| stage("State timers", e))?;
    poll.watch(display.as_fd(), 2)
        .map_err(|e| stage("watch the display", e))?;
    let mut headless =
        wm_backend_loop::headless::Events::new(&poll, options.refresh, None, None, false)
            .map_err(|e| stage("headless events", e))?;
    wm::internals::backend::initial_frame(&mut s, None, &mut headless, &poll)
        .map_err(|e| stage("initial frame", e))?;
    let first_output = s.outputs[0].native_size();
    let devices = input::Devices::add(&mut s, first_output);
    let hdr = hdr::Hooks::new(&poll, kms_options).map_err(|e| stage("hdr auto wake", e))?;

    Ok(Fixture {
        devices,
        state: s,
        display,
        poll,
        headless,
        clock,
        refresh: options.refresh,
        clients: Vec::new(),
        hdr,
        xserver: None,
    })
}
