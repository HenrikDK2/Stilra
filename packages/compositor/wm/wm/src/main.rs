mod args;
mod backend;
mod capture;
mod config;
mod drag;
mod handlers;
mod input;
mod output;
mod render;
mod session;
mod state;
mod trace;
mod xwayland;
use config::{notice, overlay};
use input::{cursor_theme, input_devices, pointer};
use output::scale;
use render::{animation, effects, gpu};
use session::{autostart, socket, spawn};
use state::State;
use std::io::{self, Write};

use wayland_server::Display;

use wm_core::config::Config;
#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let Some(mut options) = args::parse()? else {
        return Ok(());
    };

    options.renderer.prepare()?;
    let scale = args::time_scale(&options.backend);
    let signals = stilra_sys::event::Signals::with_shutdown_deadline(
        std::time::Duration::from_secs(2) / scale,
    )?;
    let mut startup = (options.backend == "kms" && !options.kms_options.dry)
        .then(|| backend::kms::startup::deadline(scale))
        .transpose()?;

    let Some(config::startup::Startup {
        path: config_path,
        mut watch,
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
        backend::kms::Plan::dry_run(&kms_options)?;
        return Ok(());
    }

    let runtime = std::env::var_os("XDG_RUNTIME_DIR").ok_or("missing runtime directory")?;
    let restricted = greeter_binary.is_some();
    let (socket, name) = socket::open(name, &runtime, restricted)?;
    let name = name.as_str();
    let mut d = Display::new()?;
    let mut handle = d.handle();
    handlers::register(&handle, backend == "headless", kms_options.fake.is_some())?;

    let commands = |c: &Config| config::commands(c, &terminal, &launcher);
    let (term, launch) = commands(&config);

    let devices = (backend == "kms")
        .then(backend::kms::devices::Devices::new)
        .transpose()?
        .map(std::cell::RefCell::new);
    let plan = devices
        .as_ref()
        .map(|devices| devices.borrow_mut().discover(&kms_options))
        .transpose()?;

    if let Some(p) = &plan {
        size = (p.mode.hdisplay.into(), p.mode.vdisplay.into())
    }

    let refresh_mhz = args::refresh_mhz(plan.as_ref(), &backend, refresh);

    let mut xserver = if xmode == xwayland::Mode::Off {
        None
    } else {
        Some(xwayland::Server::reserve(
            std::path::Path::new("/tmp"),
            std::path::Path::new(&runtime),
        )?)
    };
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
    s.start_outputs(&handle, refresh_mhz, outputs, &config, &backend);
    let canvas = (s.w, s.h);
    renderer.open_into(&mut s, gpu_retry, &backend, canvas, scale)?;
    s.backdrop.set_prewarm(s.gpu_recovery.is_none());
    s.pixel_pool = args::pixel_pool(render_threads)?;
    let fake_clock = kms_options.fake_clock(refresh);
    s.fake_kms_clock = fake_clock.is_some();
    kms_options.start_planes(&mut s, planes, plan.as_ref())?;
    s.direct_dmabuf = backend == "headless";
    s.idle.suspend_enabled = !restricted
        && (backend != "headless"
            || std::env::var_os("WM_TEST_LOGIND").is_some()
                && std::env::var_os("DBUS_SYSTEM_BUS_ADDRESS").is_some());
    s.share.refresh_mhz = refresh_mhz as u32;
    s.set_time_scale(scale);
    kms_options.start_color(&mut s, plan.as_ref(), &backend, outputs);
    let companions = s.apply_startup_config(config, keyboard)?;
    s.show_errors(&errors)?;
    s.xkeys = xkeys;
    let poll = s.dma_poll.clone();
    s.notice.configure(term, launch, config_path.as_deref());
    companions.configure(&mut s, config_path.as_deref());
    let mut screensaver = session::watch(&mut s, &poll, watch.as_ref(), socket.as_ref(), &d)?;

    if !restricted {
        // The portal connects before any public client is accepted.
        s.programs
            .boot_portal(&poll, &mut handle, config_path.as_deref())?;
    }

    if let Some(x) = &mut xserver {
        x.listen(&poll)?;

        if xmode == xwayland::Mode::On {
            x.start(&poll, &s.programs.signals, &mut handle)?;
        }
    }

    let mut headless = backend::headless::Events::new(&poll, refresh, dump, fake_clock)?;
    let watchdog = args::stall_watchdog(&backend, scale);
    let mut kms = backend::kms::devices::start(plan, devices.as_ref(), &poll, watchdog.as_ref())?;

    let mut nested = if backend == "nested" {
        use backend::nested::Host;

        Some(Host::start(&mut s, outputs, &kms_options, &poll)?)
    } else {
        if let Some(k) = &mut kms {
            k.open_inputs(&mut s)?;
            k.draw(&mut s)?;
        } else if s.fake_kms_clock
            && (s.gpu.is_some() || std::env::var_os("WM_TEST_KMS_SEAT").is_some())
        {
            s.copier.prepare();
            headless.draw(&mut s, &poll, false)?;
        } else {
            gpu::initial_frame(&mut s, &poll)?;
        }

        None
    };
    let mut starts = autostart::Autostart::new(&poll, scale)?;
    let mut greeter = session::greeter::Greeter::launch(
        greeter_binary.as_deref(),
        &mut handle,
        &s.programs.signals,
    )?;
    println!("{name}");
    io::stdout().flush()?;
    let measure_compose = std::env::var_os("WM_BENCH_COMPOSE").is_some();

    if !restricted {
        starts.configure(&s)?;
    }

    while !s.exit {
        let token = backend::kms::devices::wait(devices.as_ref(), watchdog.as_ref(), &poll)?;

        match token {
            handlers::linux_dmabuf::fence::TOKEN => s.ready_dma(),
            handlers::commit_timing::TOKEN => s.timing_wake()?,
            capture::TOKEN => s.capture_fence_ready(),
            effects::PREWARM_TOKEN => s.backdrop.prewarm_ready(&mut s.dirty),
            token @ gpu::COMPLETE..=gpu::CAPTURE => s.gpu_wake(token, &poll, refresh)?,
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
            8 => {
                config::saved(
                    watch.as_mut().unwrap(),
                    config_path.as_deref(),
                    &mut s,
                    &commands,
                    &mut starts,
                    name,
                )?;

                if let Some(server) = &mut xserver {
                    server.rematch_classes();
                }
            }

            handlers::security_context::BASE..xwayland::LISTENER => {
                s.security_ready(token, &mut handle)?;
            }
            xwayland::WIRE | xwayland::TRANSFER.. => {}
            xwayland::LISTENER => {
                let x = xserver.as_mut().unwrap();

                if let Err(e) = x.start(&poll, &s.programs.signals, &mut handle) {
                    eprintln!("Xwayland startup failed: {e}");
                    x.reject_pending()?;
                }
            }
            xwayland::READY => xserver.as_mut().unwrap().ready(&mut s, &poll)?,
            5 => headless.tick(&mut s, refresh)?,
            1 => socket::accept_clients(socket.as_ref().unwrap(), &s.policy, &mut handle)?,
            2 => {
                d.dispatch_clients(&mut s)?;
                s.cleanup();
                s.update_dnd(0);
            }
            4 => nested.as_mut().unwrap().dispatch(&mut s)?,
            3 => match s.programs.signals.read()? {
                (12, _) if devices.is_none() => s.exit = true,
                (17, _) => {
                    if let Some(greeter) = &mut greeter {
                        if greeter.exited()? {
                            break;
                        }

                        continue;
                    }

                    s.reap_programs();

                    if let Some(x) = &mut xserver {
                        x.reap(&mut s, &poll)?;
                    }
                }
                (10, _) if devices.is_none() => {
                    headless.request_dump();
                }
                _ => {}
            },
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

        if let Some(x) = &mut xserver {
            x.update(&mut s, &poll, token)?;
        }

        s.schedule_commits()?;
        s.before_draw(&handle);

        if let Some(k) = &mut kms {
            k.draw(&mut s)?
        } else if let Some(n) = &mut nested {
            n.draw(&mut s)?;
        } else if devices.is_none() {
            headless.draw(&mut s, &poll, measure_compose)?;
        }

        if kms.as_ref().is_some_and(|active| active.presented()) {
            startup.take();
        }

        s.flush_capture();
        headless.finish_dump(&mut s)?;
        #[cfg(feature = "input-trace")]
        s.trace.before_client_flush();
        d.flush_clients()?;
        s.shm_retirement.submit();
    }

    drop(greeter);
    drop(kms);
    s.trace.write()?;

    Ok(())
}
