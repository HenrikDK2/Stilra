//! The product event loop: boot from command-line options, then serve until exit.

use crate::{
    Parts, State, args, autostart, backend, config, ctl, diagnostics, gpu, handlers, input_devices,
    profile, session, socket, spawn, trace, xwayland,
};

use wayland_server::Display;

use crate::backend::kms::Start as _;
use wm_core::config::Config;

pub(crate) mod wake;

#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
pub(crate) fn run(mut options: args::Options) -> Result<(), Box<dyn std::error::Error>> {
    // The greeter compositor handles every keystroke typed at the login screen.
    if options.greeter.is_some() {
        stilra_sys::secret::disable_dumps()?;
    }

    gpu::Selection::prepare()?;

    // Best effort: a failure only keeps the inherited soft limit.
    let _ = stilra_sys::file_limit::raise_to_hard();

    let scale = args::time_scale(&options.backend);
    let signals = stilra_sys::event::Signals::with_shutdown_deadline(
        std::time::Duration::from_secs(2) / scale,
    )?;
    let Some(config::startup::Startup {
        path: config_path,
        watch,
        loaded: config::Loaded {
            mut config,
            keyboard,
        },
        errors,
    }) = config::startup::load(&mut options)?
    else {
        return Ok(());
    };
    let args::Options {
        trace_events,
        xkeys,
        xmode,
        refresh,
        name,
        mut size,
        outputs,
        path,
        dump,
        backend,
        terminal,
        launcher,
        modifier,
        mut kms_options,
        render_threads,
        renderer,
        gpu_retry,
        planes,
        greeter: greeter_binary,
        ..
    } = options;

    kms_options.configure(&backend, &config)?;

    if kms_options.dry {
        backend::kms::dry_run(&kms_options, renderer)?;
        return Ok(());
    }

    let runtime = std::env::var_os("XDG_RUNTIME_DIR").ok_or("missing runtime directory")?;
    let restricted = greeter_binary.is_some();
    let (socket, name) = socket::open(name, &runtime, restricted)?;
    let name = name.as_str();
    profile::Control::startup(restricted);
    stilra_trace::profile::instant!("wm-startup", [1, 0, 0, 0]);
    diagnostics::session(name, &backend);
    let mut d = Display::new()?;
    let mut handle = d.handle();
    handlers::register(&handle, backend == "headless", kms_options.fake.is_some())?;

    let commands = |c: &Config, search: &mut stilra_desktop::ExecutableSearch| {
        config::commands(c, &terminal, &launcher, Some(search))
    };

    let (term, launch) = config::commands(&config, &terminal, &launcher, None);

    let Some(backend::kms::startup::Startup {
        devices,
        plan,
        deadline: mut startup,
    }) = backend::kms::startup::Startup::prepare(&backend, &kms_options, &signals, scale)?
    else {
        return Ok(());
    };

    if let Some(p) = &plan {
        size = (p.mode.hdisplay.into(), p.mode.vdisplay.into())
    }

    let refresh_mhz = args::refresh_mhz(plan.as_ref(), &backend, refresh);

    let mut xserver = session::reserve_x11(xmode, &runtime, backend == "headless")?;
    let programs = spawn::Programs::new(
        signals,
        term.clone(),
        launch.clone(),
        name.to_owned(),
        xserver
            .as_ref()
            .map(|x| (x.display.as_str(), x.authority())),
        scale,
        std::sync::Arc::new(spawn::PortalPeer),
    )?;
    let mut s = State::new(
        size.0,
        size.1,
        programs,
        trace::Trace::new(path.filter(|_| !restricted), trace_events)?,
        modifier.xkb(),
        std::mem::take(&mut config.layouts),
    )?;
    s.greeter = restricted;
    s.presentation_clock = backend != "headless";
    s.start_outputs(&handle, refresh_mhz, outputs, &config, &backend);
    // Companions load fonts and config while the renderer opens; the socket queues them.
    config::startup::Companions::start(&mut config, &mut s, term, launch, config_path.as_deref());
    stilra_trace::profile::instant!("wm-startup", [2, 0, 0, 0]);
    let canvas = (s.w, s.h);
    crate::gpu::lost::open_into(renderer, &mut s, gpu_retry, &backend, canvas, scale)?;
    stilra_trace::profile::instant!("wm-startup", [3, 0, 0, 0]);
    s.pixel_pool = args::pixel_pool(render_threads)?;
    let fake_clock = kms_options.fake_clock(refresh);
    s.fake_kms_clock = fake_clock.is_some();
    kms_options.start_planes(&mut s, planes, plan.as_ref())?;
    s.direct_dmabuf = backend == "headless";
    s.idle.suspend_enabled = session::suspend_enabled(restricted, &backend);
    s.share.refresh_mhz = refresh_mhz as u32;
    s.set_time_scale(scale);
    kms_options.start_color(&mut s, plan.as_ref(), &backend);
    s.apply_startup_config(config, keyboard)?;
    s.show_errors(&errors)?;
    s.x.keys = xkeys;
    let poll = s.dma_poll.clone();
    let mut profile = profile::Control::new(runtime.as_ref(), name, &s, restricted, &backend)?;
    let mut screensaver = session::watch(&mut s, &poll, watch.as_ref(), socket.as_ref(), &d)?;
    let mut reload = config::Reload::for_watch(watch, &poll)?;
    let control = ctl::Endpoint::open(&runtime, name, restricted, &poll);
    let mut hdr = backend::kms::hdr_auto::Wake::new(&poll)?;

    session::boot_portal(&mut s, &poll, &mut handle, config_path.as_deref())?;

    session::start_x11(&mut xserver, xmode, &poll, &s, &mut handle)?;

    session::serve_early(&mut d, &mut s, &mut handle, socket.as_ref())?;

    let independent_clocks =
        backend == "headless" && (outputs > 1 || s.outputs[0].refresh_mhz != refresh_mhz);
    let mut headless =
        backend::headless::Events::new(&poll, refresh, dump, fake_clock, independent_clocks)?;
    let watchdog = args::stall_watchdog(&backend, scale)?;
    let mut kms = backend::kms::devices::start(plan, devices.as_ref(), &poll, watchdog.as_ref())?;

    if !restricted && let Some(session) = kms.as_mut() {
        session.inherit_link();
    }
    backend::initial_frame(&mut s, kms.as_mut(), &mut headless, &poll)?;
    stilra_trace::profile::instant!("wm-startup", [4, 0, 0, 0]);
    // Captures that waited for the initial frame were answered with it.
    s.flush_client_events(&mut d)?;
    diagnostics::phase("initial-frame");
    diagnostics::outputs(&s);
    let mut starts = autostart::Autostart::new(&poll, scale)?;
    let mut greeter = session::greeter::Greeter::launch(
        greeter_binary.as_deref(),
        &mut handle,
        &s.programs.signals,
    )?;
    let mut latency = session::ready(name, xserver.as_ref())?;
    stilra_trace::profile::instant!("wm-startup", [5, 0, 0, 0]);
    let measure_compose = stilra_sys::test_var!("WM_BENCH_COMPOSE").is_some();

    starts.configure(&s)?;
    stilra_trace::profile::instant!("wm-startup", [6, 0, 0, 0]);

    while !s.exit {
        latency.tick();
        let repaint_wait = kms.as_ref().and_then(|session| session.profile_wait(&s));
        let token = backend::wait(&headless, devices.as_ref(), watchdog.as_ref(), &poll)?;
        drop(repaint_wait);
        session::latency::phase(session::latency::HANDLER, token);
        let handler = stilra_trace::profile::span!("event-handler", [token, 0, 0, 0]);
        let wake_began = stilra_sys::event::handler_start();

        let serial = s.serial;
        match token {
            profile::TOKEN => profile
                .as_mut()
                .unwrap()
                .dispatch(&mut s, config_path.as_deref())?,
            ctl::TOKEN if control.is_some() => control.as_ref().unwrap().serve(|line| {
                let kms = Parts::new(devices.as_ref(), &mut kms, &poll, watchdog.as_ref());
                let mut target =
                    ctl::Live::new(&mut s, &mut kms_options, kms, config_path.as_deref());
                ctl::run(&mut target, line)
            })?,
            backend::kms::hdr_auto::TOKEN => hdr.fired()?,
            profile::BISECT_TIMER => profile.as_mut().unwrap().expire_bisect(&mut s)?,
            token if wake::owned(token) => wake::serve(&mut s, token, &poll, refresh)?,
            autostart::TOKEN => starts.fired(&mut s, name)?,
            session::idle::screensaver::TOKEN => {
                session::idle::screensaver::dispatch(&mut screensaver, &mut s, &poll);
            }
            spawn::PORTAL_TOKEN => s.programs.portal_fired(&mut handle),
            9 => break,
            8 => reload.as_mut().unwrap().saved(s.seat.binding())?,
            config::RELOAD_TOKEN => config::apply_saved(
                reload.as_mut().unwrap(),
                &mut s,
                &commands,
                &mut starts,
                xserver.as_mut(),
                (
                    Parts::new(devices.as_ref(), &mut kms, &poll, watchdog.as_ref()),
                    &mut kms_options,
                ),
            )?,

            handlers::security_context::BASE..xwayland::LISTENER => {
                s.security_ready(token, &mut handle)?;
            }
            xwayland::WIRE | xwayland::TRANSFER.. => {}
            xwayland::LISTENER => {
                session::xwayland_listener(xserver.as_mut().unwrap(), &poll, &s, &mut handle)?;
            }
            xwayland::READY => xserver.as_mut().unwrap().ready(&mut s, &poll)?,
            5 => headless.tick(&mut s, refresh)?,
            1 => socket::accept_clients(socket.as_ref().unwrap(), &s, &mut handle)?,
            2 => {
                s.dispatch_clients(&mut d)?;
                s.update_dnd(0);
            }
            3 => {
                if session::signal(
                    &mut s,
                    &poll,
                    &mut greeter,
                    &mut xserver,
                    &mut headless,
                    devices.is_none(),
                )? {
                    break;
                }
            }
            backend::kms::devices::TOKEN if devices.is_some() => {
                let devices = devices.as_ref().unwrap();
                backend::kms::devices::dispatch(
                    devices,
                    &mut kms,
                    &mut kms_options,
                    &poll,
                    watchdog.as_ref().unwrap(),
                    &mut s,
                )?;
            }
            token if input_devices::source::owns(token) => s.read_fake_input(token)?,
            token if kms.is_some() => kms.as_mut().unwrap().dispatch(token, &mut s)?,
            _ if devices.is_some() => {}
            token => headless.fake_event(token, &poll, &mut s)?,
        }

        drop(handler);
        stilra_sys::event::handler_done(token, wake_began);

        profile::Control::apply_toggle(profile.as_mut(), &mut s);

        if let Some(x) = &mut xserver {
            x.update(&mut s, &poll, token)?;
        }

        hdr.step(
            (&devices, &mut kms, &poll, &watchdog),
            (&mut kms_options, &mut s),
        );
        s.schedule_commits()?;
        s.before_draw(&handle);

        profile::Control::stall_next_frame(profile.as_mut(), &mut s);
        session::latency::phase(session::latency::DRAW, token);

        let drawn = (&mut kms, &mut headless);
        let input = s.pending_input(serial, &mut d);
        backend::draw(
            drawn,
            (&mut s, &poll),
            (devices.is_some(), measure_compose),
            input,
        )?;

        profile::Control::flush_captures(profile.as_ref(), &mut s);
        s.schedule_diagnostics();

        startup.take_if(|_| kms.as_ref().is_some_and(|active| active.presented()));

        s.flush_capture();
        headless.finish_dump(&mut s)?;
        s.flush_client_events(&mut d)?;
        s.settle_shm();
    }

    if greeter
        .as_ref()
        .is_some_and(session::greeter::Greeter::started_stilra)
        && let Some(session) = kms.as_mut()
    {
        session.handoff();
    }

    drop(greeter);
    drop(kms);

    session::finish(&mut s, devices, restricted)
}
