//! The product event loop: boot from command-line options, then serve until exit.

use crate::{
    Parts, args, autostart, backend, config, ctl, diagnostics, handlers, input_devices, profile,
    session, socket, spawn, xwayland,
};

use wm_core::config::Config;

mod boot;
pub(crate) mod wake;

#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
pub(crate) fn run(options: args::Options) -> Result<(), Box<dyn std::error::Error>> {
    let Some(boot::Booted {
        state: mut s,
        display: mut d,
        mut handle,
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
        mut kms_options,
        kms_startup:
            backend::kms::startup::Startup {
                devices,
                plan,
                deadline: mut startup,
            },
        mut xserver,
    }) = boot::start(options)?
    else {
        return Ok(());
    };
    let name = name.as_str();
    let commands = |c: &Config, search: &mut stilra_desktop::ExecutableSearch| {
        config::commands(c, &terminal, &launcher, Some(search))
    };

    let poll = s.sync.poll.clone();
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

    if !restricted && kms.as_mut().is_some_and(|session| session.inherit_link()) {
        s.begin_login(&[s.outputs[0].id]);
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
        &s.session.programs.signals,
        diagnostics::disconnected,
    )?;
    let (mut latency, launcher_link) = session::ready(name, xserver.as_ref())?;
    stilra_trace::profile::instant!("wm-startup", [5, 0, 0, 0]);

    starts.wait_for(launcher_link, &poll)?;
    starts.configure(&s)?;
    stilra_trace::profile::instant!("wm-startup", [6, 0, 0, 0]);

    let mut batch = [0u64; 64];

    'events: while !s.session.exit {
        latency.tick();
        let repaint_wait = kms.as_ref().and_then(|session| session.profile_wait(&s));
        // PERF: park `profile-resources` when the compositor blocks idle with no
        // pending damage or animations, and wake it as soon as an event arrives.
        if s.dirty.is_empty() && !s.any_animation_active() {
            profile::Control::set_idle(true);
        }
        let count = backend::wait_batch(
            &headless,
            devices.as_ref(),
            watchdog.as_ref(),
            &poll,
            &mut batch,
        )?;
        profile::Control::set_idle(false);
        drop(repaint_wait);

        let serial = s.serial;
        let seq = s.clock.seq;
        s.pointer.motion.clear_coalesced_in_place();
        let mut evdev_only = count > 0;
        let (mut last_token, mut x_sync) = (0, false);

        for &token in &batch[..count] {
            last_token = token;
            x_sync = true;
            session::latency::phase(session::latency::HANDLER, token);
            let handler = stilra_trace::profile::span!("event-handler", [token, 0, 0, 0]);
            let wake_began = stilra_sys::event::handler_start();

            match token {
                profile::TOKEN => {
                    evdev_only = false;
                    profile
                        .as_mut()
                        .unwrap()
                        .dispatch(&mut s, config_path.as_deref())?;
                }
                ctl::TOKEN if control.is_some() => {
                    evdev_only = false;
                    control.as_ref().unwrap().serve(|line| {
                        let kms = Parts::new(devices.as_ref(), &mut kms, &poll, watchdog.as_ref());
                        let mut target =
                            ctl::Live::new(&mut s, &mut kms_options, kms, config_path.as_deref());
                        ctl::run(&mut target, line).map_err(|refusal| refusal.0)
                    })?;
                }
                backend::kms::hdr_auto::TOKEN => {
                    evdev_only = false;
                    hdr.fired()?;
                }
                profile::BISECT_TIMER => {
                    evdev_only = false;
                    profile.as_mut().unwrap().expire_bisect(&mut s)?;
                }
                token if wake::owned(token) => {
                    evdev_only = false;
                    wake::serve(&mut s, token, &poll, refresh)?;
                }
                autostart::TOKEN => {
                    evdev_only = false;
                    starts.fired(&mut s, name)?;
                }
                session::idle::screensaver::TOKEN => {
                    evdev_only = false;
                    session::idle::screensaver::dispatch(&mut screensaver, &mut s, &poll)
                }
                spawn::PORTAL_TOKEN => {
                    evdev_only = false;
                    s.session.programs.portal_fired(&mut handle);
                }
                9 => break 'events,
                8 => {
                    evdev_only = false;
                    reload.as_mut().unwrap().saved(s.seat.binding())?;
                }
                config::RELOAD_TOKEN => {
                    evdev_only = false;
                    config::apply_saved(
                        reload.as_mut().unwrap(),
                        &mut s,
                        &commands,
                        &mut starts,
                        xserver.as_mut(),
                        (
                            Parts::new(devices.as_ref(), &mut kms, &poll, watchdog.as_ref()),
                            &mut kms_options,
                        ),
                    )?;
                }
                handlers::security_context::BASE..xwayland::LISTENER => {
                    evdev_only = false;
                    s.security_ready(token, &mut handle)?;
                }
                xwayland::WIRE | xwayland::TRANSFER.. => {
                    evdev_only = false;
                    if let Some(x) = &mut xserver {
                        x.update(&mut s, &poll, token)?;
                        x_sync = false;
                    }
                }
                xwayland::LISTENER => {
                    evdev_only = false;
                    session::xwayland_listener(xserver.as_mut().unwrap(), &poll, &s, &mut handle);
                }
                xwayland::READY => {
                    evdev_only = false;
                    xserver.as_mut().unwrap().ready(&mut s, &poll)?;
                }
                5 => {
                    evdev_only = false;
                    headless.tick(&mut s, refresh)?;
                }
                1 => {
                    evdev_only = false;
                    socket::accept_clients(socket.as_ref().unwrap(), &s, &mut handle)?;
                }
                2 => {
                    evdev_only = false;
                    s.dispatch_clients(&mut d)?;
                    s.update_dnd(0);
                }
                3 => {
                    evdev_only = false;
                    if session::signal(
                        &mut s,
                        &poll,
                        &mut greeter,
                        &mut xserver,
                        &mut headless,
                        devices.is_none(),
                    )? {
                        break 'events;
                    }
                }
                backend::kms::devices::TOKEN if devices.is_some() => {
                    evdev_only = false;
                    backend::kms::devices::dispatch(
                        devices.as_ref().unwrap(),
                        &mut kms,
                        &mut kms_options,
                        &poll,
                        watchdog.as_ref().unwrap(),
                        &mut s,
                    )?;
                }
                token if input_devices::source::owns(token) => {
                    evdev_only = false;
                    s.read_fake_input(token)?;
                }
                token if kms.is_some() => {
                    if token < (1 << 54) {
                        evdev_only = false;
                    }
                    kms.as_mut().unwrap().dispatch(token, &mut s)?;
                }
                _ if devices.is_some() => {
                    evdev_only = false;
                }
                token => {
                    evdev_only = false;
                    headless.fake_event(token, &poll, &mut s)?;
                }
            }

            drop(handler);
            stilra_sys::event::handler_done(token, wake_began);
            if s.session.exit {
                break;
            }
        }

        profile::Control::apply_toggle(profile.as_mut(), &mut s);
        if x_sync && let Some(x) = &mut xserver {
            x.update(&mut s, &poll, 0)?;
        }
        backend::kms::resume::step(
            (devices.as_ref(), &poll, watchdog.as_ref()),
            &mut kms,
            &mut kms_options,
            &mut s,
        )?;
        hdr.step(
            (&devices, &mut kms, &poll, &watchdog),
            (&mut kms_options, &mut s),
        );
        s.schedule_commits()?;
        s.before_draw(&handle);
        profile::Control::stall_next_frame(profile.as_mut(), &mut s);
        session::latency::phase(session::latency::DRAW, last_token);
        let input = s.pending_input(serial, &mut d);
        backend::draw(
            (&mut kms, &mut headless),
            (&mut s, &poll),
            devices.is_some(),
            input,
        )?;
        profile::Control::flush_captures(profile.as_ref(), &mut s);
        s.schedule_diagnostics();
        startup.take_if(|_| kms.as_ref().is_some_and(|active| active.presented()));
        s.flush_capture();
        headless.finish_dump(&mut s)?;
        if s.needs_client_flush(serial, seq, evdev_only) {
            s.flush_client_events(&mut d)?;
        }
        s.settle_shm();
        s.settle_fence_timer();
        s.watch_overdue_frames()?;
        stilra_sys::file_limit::restock();
    }

    if let Some(ending) = greeter
        .as_ref()
        .and_then(session::greeter::Greeter::started_stilra)
        && let Some(session) = kms.as_mut()
    {
        session.handoff(ending, &mut s);
    }

    drop(greeter);
    drop(kms);

    session::finish(&mut s, devices, restricted)
}
