//! Booting the compositor from command-line options up to a configured `State`.

use crate::output::hotplug::start_outputs;
use crate::state::init::InitState as _;
use crate::state::time_scale::TimeScaleState as _;
use std::ffi::OsString;
use std::path::PathBuf;

use stilra_config::WatchedConfig;
use wayland_server::Display;
use wayland_server::DisplayHandle;
use wayland_server::ListeningSocket;

use crate::State;
use crate::args;
use crate::backend;
use crate::backend::kms::Start as _;
use crate::config;
use crate::diagnostics;
use crate::handlers;
use crate::profile;
use crate::session;
use crate::socket;
use crate::spawn;
use crate::trace;
use crate::xwayland;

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
    pub xmode: xwayland::Mode,
    pub fake_clock: Option<backend::kms::fake_clock::Clock>,
    pub terminal: Option<String>,
    pub launcher: Option<String>,
    pub greeter_binary: Option<PathBuf>,
    pub config_path: Option<PathBuf>,
    pub watch: Option<WatchedConfig>,
    pub kms_options: backend::kms::Options,
    pub kms_startup: backend::kms::startup::Startup,
    pub xserver: Option<xwayland::Server>,
}

pub(super) fn start(
    mut options: args::Options,
) -> Result<Option<Booted>, Box<dyn std::error::Error>> {
    #[cfg(feature = "testing")]
    if crate::dumps::report()? {
        return Ok(None);
    }

    // Best effort: a failure only keeps the inherited soft limit.
    let _ = stilra_sys::file_limit::raise_to_hard();

    let scale = crate::state::time_scale::for_backend(&options.backend);
    let signals = stilra_sys::event::Signals::with_shutdown_deadline(
        std::time::Duration::from_secs(2) / scale,
    )?;
    // Before config, companions, clients, D-Bus and rtkit: none of them may see CAP_SYS_NICE.
    crate::privilege::open_and_drop(options.renderer, &options.backend)?;
    let Some(startup) = config::startup::load(&mut options)? else {
        return Ok(None);
    };

    options
        .kms_options
        .configure(&options.backend, &startup.loaded.config)?;

    if options.kms_options.dry {
        backend::kms::dry_run(&options.kms_options, options.renderer)?;
        return Ok(None);
    }

    let Some(kms_startup) = backend::kms::startup::Startup::prepare(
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
    startup: config::startup::Startup,
    kms_startup: backend::kms::startup::Startup,
    signals: stilra_sys::event::Signals,
    scale: u32,
) -> Result<Booted, Box<dyn std::error::Error>> {
    let config::startup::Startup {
        path: config_path,
        watch,
        loaded:
            config::Loaded {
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
    let (socket, name) = socket::open(name, &runtime, restricted)?;
    profile::Control::startup(restricted);
    stilra_trace::profile::instant!("wm-startup", [1, 0, 0, 0]);
    diagnostics::session(&name, &backend);
    let display = Display::new()?;
    let handle = display.handle();
    handlers::register(&handle, backend == "headless", kms_options.fake.is_some())?;

    let (term, launch) = config::commands(&config, &terminal, &launcher, None);

    if let Some(p) = &kms_startup.plan {
        size = (p.mode.hdisplay.into(), p.mode.vdisplay.into())
    }

    let refresh_mhz = args::refresh_mhz(kms_startup.plan.as_ref(), &backend, refresh);
    let xserver = session::reserve_x11(xmode, &runtime, backend == "headless")?;
    let programs = spawn::Programs::new(
        signals,
        term.clone(),
        launch.clone(),
        name.clone(),
        xserver
            .as_ref()
            .map(|x| (x.display.as_str(), x.authority())),
        scale,
        std::sync::Arc::new(spawn::PortalPeer),
    )?;
    let mut state = State::new(
        size.0,
        size.1,
        programs,
        trace::Trace::new(path.filter(|_| !restricted), trace_events)?,
        modifier.xkb(),
        std::mem::take(&mut config.layouts),
    )?;
    let fake_clock = configure_state(
        (&mut state, &handle),
        (&backend, restricted, scale, refresh_mhz, refresh, outputs),
        (term, launch, config_path.as_deref()),
        (renderer, gpu_retry, render_threads, planes, xkeys),
        (&mut kms_options, kms_startup.plan.as_ref()),
        (config, keyboard, &errors),
    )?;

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

fn configure_state(
    (state, handle): (&mut State, &DisplayHandle),
    (backend, restricted, scale, refresh_mhz, refresh, outputs): (&str, bool, u32, i32, u32, usize),
    (term, launch, config_path): (String, String, Option<&std::path::Path>),
    (renderer, gpu_retry, render_threads, planes, xkeys): (
        crate::gpu::Selection,
        crate::gpu::lost::Retry,
        usize,
        Option<crate::render::planes::PlaneModel>,
        xwayland::Keys,
    ),
    (kms_options, plan): (&mut backend::kms::Options, Option<&backend::kms::Plan>),
    (mut config, keyboard, errors): (
        wm_core::config::Config,
        Option<crate::input::layouts::PreparedLayouts>,
        &[String],
    ),
) -> Result<Option<backend::kms::fake_clock::Clock>, Box<dyn std::error::Error>> {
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
    let fake_clock = kms_options.fake_clock(refresh);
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
