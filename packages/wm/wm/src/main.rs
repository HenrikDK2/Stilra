mod args;
mod backend;
mod capture;
mod config;
mod ctl;
mod diagnostics;
mod drag;
mod handlers;
mod input;
mod output;
mod profile;
mod render;
mod session;
mod state;
#[cfg(feature = "testing")]
mod test_control;
mod trace;
mod xwayland;
use backend::kms::hdr_switch::Parts;
use config::{notice, overlay};
use input::{cursor_theme, input_devices, pointer};
use output::scale;
use render::{animation, effects, gpu};
use session::{autostart, socket, spawn};
use state::State;

use wayland_server::Display;

use wm_core::config::Config;

fn main() -> std::process::ExitCode {
    diagnostics::run(run)
}

#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
fn run(mut options: args::Options) -> Result<(), Box<dyn std::error::Error>> {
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
        backend::kms::Plan::dry_run(&kms_options, renderer)?;
        return Ok(());
    }

    let runtime = std::env::var_os("XDG_RUNTIME_DIR").ok_or("missing runtime directory")?;
    let restricted = greeter_binary.is_some();
    let (socket, name) = socket::open(name, &runtime, restricted)?;
    let name = name.as_str();
    profile::Control::startup(restricted);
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
    )?;
    let mut s = State::new(
        size.0,
        size.1,
        programs,
        trace::Trace::new(path.filter(|_| !restricted), trace_events)?,
        modifier,
        std::mem::take(&mut config.layouts),
    )?;
    s.greeter = restricted;
    s.presentation_clock = backend != "headless";
    s.start_outputs(&handle, refresh_mhz, outputs, &config, &backend);
    // Companions load fonts and config while the renderer opens; the socket queues them.
    config::startup::Companions::start(&mut config, &mut s, term, launch, config_path.as_deref());
    let canvas = (s.w, s.h);
    renderer.open_into(&mut s, gpu_retry, &backend, canvas, scale)?;
    s.backdrop.set_prewarm(s.gpu_recovery.is_none());
    s.pixel_pool = args::pixel_pool(render_threads)?;
    let fake_clock = kms_options.fake_clock(refresh);
    s.fake_kms_clock = fake_clock.is_some();
    kms_options.start_planes(&mut s, planes, plan.as_ref())?;
    s.direct_dmabuf = backend == "headless";
    s.idle.suspend_enabled = session::suspend_enabled(restricted, &backend);
    s.share.refresh_mhz = refresh_mhz as u32;
    s.set_time_scale(scale);
    kms_options.start_color(&mut s, plan.as_ref(), &backend, outputs);
    s.apply_startup_config(config, keyboard)?;
    s.show_errors(&errors)?;
    s.xkeys = xkeys;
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

    let mut nested = if backend == "nested" {
        use backend::nested::Host;

        Some(Host::start(&mut s, outputs, &kms_options, &poll)?)
    } else {
        backend::initial_frame(&mut s, kms.as_mut(), &mut headless, &poll)?;
        None
    };
    diagnostics::phase("initial-frame");
    diagnostics::outputs(&s);
    let mut starts = autostart::Autostart::new(&poll, scale)?;
    let mut greeter = session::greeter::Greeter::launch(
        greeter_binary.as_deref(),
        &mut handle,
        &s.programs.signals,
    )?;
    let mut latency = session::ready(name, xserver.as_ref())?;
    let measure_compose = std::env::var_os("WM_BENCH_COMPOSE").is_some();

    starts.configure(&s)?;

    while !s.exit {
        latency.tick();
        let repaint_wait = kms.as_ref().and_then(|session| session.profile_wait(&s));
        let token = backend::wait(&headless, devices.as_ref(), watchdog.as_ref(), &poll)?;
        drop(repaint_wait);
        session::latency::phase(session::latency::HANDLER, token);
        let handler = stilra_trace::profile::span!("event-handler", [token, 0, 0, 0]);
        let wake_began = stilra_sys::event::handler_start();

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
            handlers::linux_dmabuf::fence::TOKEN => s.ready_dma(),
            handlers::commit_timing::TOKEN => s.timing_wake()?,
            diagnostics::MAP_TIMEOUT => s.map_timeout()?,
            capture::TOKEN => s.capture_fence_ready(),
            token @ capture::IDLE_PAGES..=handlers::shm_warm::TOKEN => s.idle_pages(token)?,
            effects::PREWARM_TOKEN => s.backdrop.prewarm_ready(&mut s.dirty),
            token @ gpu::COMPLETE..=gpu::STAGING_IDLE => s.gpu_wake(token, &poll, refresh)?,
            render::animation::indicator::TOKEN => s.expire_indicator(),
            gpu::SHM_HOLD => s.expire_shm_holds(),
            token @ (10 | handlers::system_bell::TOKEN) => s.expire_overlay(token)?,
            autostart::TOKEN => starts.fired(&mut s, name)?,
            render::night_light::TOKEN => s.night_fired()?,
            session::idle::TOKEN => s.idle_timer_fired()?,
            session::idle::SUSPEND_TOKEN => s.suspend_ready(),
            session::idle::screensaver::TOKEN => {
                session::idle::screensaver::dispatch(&mut screensaver, &mut s, &poll);
            }
            spawn::PORTAL_TOKEN => s.programs.portal_fired(&mut handle),
            9 => break,
            8 => reload.as_mut().unwrap().saved(s.binding_mod)?,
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
                d.dispatch_clients(&mut s)?;
                s.cleanup();
                s.update_dnd(0);
            }
            4 => nested.as_mut().unwrap().dispatch(&mut s)?,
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

        let drawn = (&mut kms, &mut nested, &mut headless);
        backend::draw(drawn, (&mut s, &poll), (devices.is_some(), measure_compose))?;

        profile::Control::flush_captures(profile.as_ref(), &mut s);
        s.schedule_diagnostics();

        startup.take_if(|_| kms.as_ref().is_some_and(|active| active.presented()));

        s.flush_capture();
        headless.finish_dump(&mut s)?;
        #[cfg(feature = "input-trace")]
        s.trace.before_client_flush();
        State::flush_wayland(&mut d)?;
        s.settle_shm();
    }

    drop(greeter);
    drop(kms);

    session::finish(&mut s, devices, restricted)
}
