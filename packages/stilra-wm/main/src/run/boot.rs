//! Booting the compositor from command-line options up to a configured `State`.

use crate::config::ConfigState as _;
use crate::config::startup::StartupState as _;
use crate::{output::hotplug::start_outputs, state::time_scale::TimeScaleState as _};
use std::{ffi::OsString, path::PathBuf};
use wm_window::init::InitState as _;

use stilra_config::WatchedConfig;
use wayland_server::{Display, DisplayHandle, ListeningSocket};

use crate::{State, args, backend, config, handlers, profile, session};
use wm_backend_display::start::Start as _;

pub(super) struct Booted {
    pub state: State,
    pub display: Display<State>,
    pub handle: DisplayHandle,
    pub socket: Option<ListeningSocket>,
    pub name: String,
    pub runtime: OsString,
    pub restricted: bool,
    pub scale: u32,
    pub backend: String,
    pub refresh_mhz: i32,
    pub refresh: u32,
    pub dump: Option<PathBuf>,
    pub outputs: usize,
    pub xmode: wm_xwayland::Mode,
    pub fake_clock: Option<wm_backend_loop::fake_clock::Clock>,
    pub terminal: Option<String>,
    pub launcher: Option<String>,
    pub greeter_binary: Option<PathBuf>,
    pub config_path: Option<PathBuf>,
    pub watch: Option<WatchedConfig>,
    pub kms_options: wm_kms::plan::Options,
    pub kms_startup: wm_backend_display::startup::Startup,
    pub xserver: Option<wm_xwayland::Server>,
}

pub(super) fn start(
    mut options: args::Options,
) -> Result<Option<Booted>, Box<dyn std::error::Error>> {
    #[cfg(feature = "testing")]
    if wm_ops_base::dumps::report()? {
        return Ok(None);
    }

    // Best effort: a failure only keeps the inherited soft limit.
    let _ = stilra_sys::file_limit::raise_to_hard();

    let scale = wm_backend_loop::time_scale::for_backend(&options.backend);
    let signals = stilra_sys::event::Signals::with_shutdown_deadline(
        std::time::Duration::from_secs(2) / scale,
    )?;
    // Before config, companions, clients, D-Bus and rtkit: none of them may see CAP_SYS_NICE.
    crate::privilege::open_and_drop(options.renderer, &options.backend)?;
    let Some(startup) = wm_boot::config_load::load(&mut options)? else {
        return Ok(None);
    };

    options
        .kms_options
        .configure(&options.backend, &startup.loaded.config)?;

    if options.kms_options.dry {
        backend::kms::dry_run(&options.kms_options, options.renderer)?;
        return Ok(None);
    }

    let Some(kms_startup) = wm_backend_display::startup::Startup::prepare(
        &options.backend,
        &options.kms_options,
        &signals,
        scale,
    )?
    else {
        return Ok(None);
    };

    build_booted(options, startup, kms_startup, signals, scale).map(Some)
}

fn build_booted(
    options: args::Options,
    startup: wm_boot::config_load::Startup,
    kms_startup: wm_backend_display::startup::Startup,
    signals: stilra_sys::event::Signals,
    scale: u32,
) -> Result<Booted, Box<dyn std::error::Error>> {
    let wm_boot::config_load::Startup {
        path: config_path,
        watch,
        loaded:
            wm_boot::config_source::Loaded {
                mut config,
                keyboard,
                ..
            },
        errors,
    } = startup;
    let args::Options {
        name,
        mut size,
        path,
        backend,
        terminal,
        launcher,
        modifier,
        mut kms_options,
        greeter: greeter_binary,
        refresh,
        dump,
        outputs,
        xmode,
        xkeys,
        renderer,
        gpu_retry,
        render_threads,
        planes,
        trace_events,
        ..
    } = options;

    let runtime = std::env::var_os("XDG_RUNTIME_DIR").ok_or("missing runtime directory")?;
    let restricted = greeter_binary.is_some();
    let (socket, name) = wm_ops_base::session::socket::open(name, &runtime, restricted)?;
    let (display, handle) = open_display(&name, &backend, restricted, kms_options.fake.is_some())?;

    let (term, launch) = config::commands(&config, &terminal, &launcher, None);

    if let Some(p) = &kms_startup.plan {
        size = (p.mode.hdisplay.into(), p.mode.vdisplay.into())
    }

    let refresh_mhz = args::refresh_mhz(kms_startup.plan.as_ref(), &backend, refresh);
    let xserver = session::reserve_x11(xmode, &runtime, backend == "headless")?;
    let programs = session_programs(signals, &term, &launch, &name, xserver.as_ref(), scale)?;
    let mut state = State::new(
        size,
        programs,
        wm_trace_model::Trace::new(path.filter(|_| !restricted), trace_events)?,
        modifier.xkb(),
        std::mem::take(&mut config.layouts),
        crate::handlers::pass::HOOKS,
    )?;
    let settings = Settings {
        backend: &backend,
        restricted,
        scale,
        refresh_mhz,
        refresh,
        outputs,
        term,
        launch,
        config_path: config_path.as_deref(),
        renderer,
        gpu_retry,
        render_threads,
        planes,
        xkeys,
        kms_options: &mut kms_options,
        plan: kms_startup.plan.as_ref(),
        config,
        keyboard,
        errors: &errors,
    };
    let fake_clock = configure_state(&mut state, &handle, settings)?;

    Ok(Booted {
        state,
        display,
        handle,
        socket,
        name,
        runtime,
        restricted,
        scale,
        backend,
        refresh_mhz,
        refresh,
        dump,
        outputs,
        xmode,
        fake_clock,
        terminal,
        launcher,
        greeter_binary,
        config_path,
        watch,
        kms_options,
        kms_startup,
        xserver,
    })
}

fn open_display(
    name: &str,
    backend: &str,
    restricted: bool,
    fake_kms: bool,
) -> Result<(Display<State>, DisplayHandle), Box<dyn std::error::Error>> {
    profile::Control::startup(restricted);
    stilra_trace::profile::instant!("wm-startup", [1, 0, 0, 0]);
    wm_ops_base::diagnostics::log::session(name, backend);
    let display = Display::new()?;
    let handle = display.handle();
    handlers::register(&handle, backend == "headless", fake_kms)?;
    Ok((display, handle))
}

fn session_programs(
    signals: stilra_sys::event::Signals,
    term: &str,
    launch: &str,
    name: &str,
    xserver: Option<&wm_xwayland::Server>,
    scale: u32,
) -> std::io::Result<wm_session::spawn::Programs> {
    wm_session::spawn::Programs::new(
        signals,
        term.to_owned(),
        launch.to_owned(),
        name.to_owned(),
        xserver.map(|x| (x.display.as_str(), x.authority())),
        scale,
        std::sync::Arc::new(wm_window::spawn::PortalPeer),
    )
}

/// What [`configure_state`] applies to the new state.
struct Settings<'a> {
    backend: &'a str,
    restricted: bool,
    scale: u32,
    refresh_mhz: i32,
    refresh: u32,
    outputs: usize,
    term: String,
    launch: String,
    config_path: Option<&'a std::path::Path>,
    renderer: crate::gpu::Selection,
    gpu_retry: crate::gpu::lost::Retry,
    render_threads: usize,
    planes: Option<crate::render::planes::PlaneModel>,
    xkeys: wm_xwayland::Keys,
    kms_options: &'a mut wm_kms::plan::Options,
    plan: Option<&'a wm_kms::plan::Plan>,
    config: wm_core::config::Config,
    keyboard: Option<wm_input_ops::layouts::PreparedLayouts>,
    errors: &'a [String],
}

fn configure_state(
    state: &mut State,
    handle: &DisplayHandle,
    settings: Settings<'_>,
) -> Result<Option<wm_backend_loop::fake_clock::Clock>, Box<dyn std::error::Error>> {
    let Settings {
        backend,
        restricted,
        scale,
        refresh_mhz,
        refresh,
        outputs,
        term,
        launch,
        config_path,
        renderer,
        gpu_retry,
        render_threads,
        planes,
        xkeys,
        kms_options,
        plan,
        mut config,
        keyboard,
        errors,
    } = settings;
    state.session.greeter = restricted;
    state.clock.presentation = backend != "headless";

    if let Some(plan) = plan {
        state.outputs[0].name.clone_from(&plan.name);
        state.outputs[0].description.clone_from(&plan.description);
    }

    start_outputs(state, handle, refresh_mhz, outputs, &config, backend);
    // Companions load fonts and config while the renderer opens; the socket queues them.
    config::startup::Companions::start(&mut config, state, term, launch, config_path);
    stilra_trace::profile::instant!("wm-startup", [2, 0, 0, 0]);
    let canvas = (state.w, state.h);
    crate::gpu::lost::open_into(renderer, state, gpu_retry, backend, canvas, scale)?;
    stilra_trace::profile::instant!("wm-startup", [3, 0, 0, 0]);
    state.shm.pool = args::pixel_pool(render_threads)?;
    let fake_clock = wm_backend_loop::fake_clock::clock(kms_options, refresh);
    state.clock.fake_kms = fake_clock.is_some();
    kms_options.start_planes(state, planes, plan)?;
    state.direct.cpu_dmabuf = backend == "headless";
    state.session.idle.suspend.enabled = session::suspend_enabled(restricted, backend);
    state.consent.share.refresh_mhz = refresh_mhz as u32;
    state.set_time_scale(scale);
    kms_options.start_color(state, plan, backend);
    state.apply_startup_config(config, keyboard)?;
    let mut problems = errors.to_vec();
    problems.extend(state.displays.dark_outputs());
    state.show_errors(&problems)?;
    state.x.keys = xkeys;
    Ok(fake_clock)
}
