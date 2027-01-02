//! The product event loop: boot from command-line options, then serve until exit.

use crate::backend::kms::SessionLink as _;
use crate::handlers::cleanup::LifecycleCleanupState as _;
use crate::handlers::pass::PassState as _;
use crate::render::animation::login::AnimationLoginState as _;
use crate::{State, args, backend, session};
use std::process::ExitCode;
use wayland_server::Display;
use wm_backend_loop::{console, headless};
use wm_session_api::greeter;

mod boot;
mod live;
pub(crate) mod wake;
mod wakeups;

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
            wm_backend_display::startup::Startup {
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

    let poll = s.sync.poll.clone();
    let mut profile = wakeups::profile_control(runtime.as_ref(), name, &s, restricted, &backend)?;
    let mut screensaver = session::watch(&mut s, &poll, watch.as_ref(), socket.as_ref(), &d)?;
    let mut reload = wm_boot::config_source::Reload::for_watch(watch, &poll)?;
    let control = wm_ctl::Endpoint::open(&runtime, name, restricted, &poll);
    let mut hdr = wm_backend_display::hdr_auto::Wake::new(&poll)?;

    session::boot_portal(&mut s, &poll, &mut handle, config_path.as_deref())?;

    session::start_x11(&mut xserver, xmode, &poll, &s, &mut handle)?;

    session::serve_early(&mut d, &mut s, &mut handle, socket.as_ref())?;

    let independent_clocks =
        backend == "headless" && (outputs > 1 || s.outputs[0].refresh_mhz != refresh_mhz);
    let mut headless = headless::Events::new(&poll, refresh, dump, fake_clock, independent_clocks)?;
    let watchdog = args::stall_watchdog(&backend, scale)?;
    let mut kms = console::start(plan, devices.as_ref(), &poll, watchdog.as_ref())?;

    first_frame((&mut s, &mut d), kms.as_mut(), &mut headless, restricted)?;
    let mut starts = wm_capture_ops::autostart::Autostart::new(&poll, scale)?;
    let mut greeter = greeter::Greeter::launch(
        greeter_binary.as_deref(),
        &mut handle,
        &s.session.programs.signals,
        wm_seat_model::client::disconnected,
    )?;
    let (mut latency, launcher_link) = session::ready(name, xserver.as_ref())?;
    stilra_trace::profile::instant!("wm-startup", [5, 0, 0, 0]);

    starts.wait_for(launcher_link, &poll)?;
    starts.configure(&s)?;
    stilra_trace::profile::instant!("wm-startup", [6, 0, 0, 0]);

    live::Live {
        state: &mut s,
        display: &mut d,
        handle: &mut handle,
        socket: socket.as_ref(),
        name,
        refresh,
        commands: (&terminal, &launcher),
        config_path: config_path.as_deref(),
        reload: &mut reload,
        kms_options: &mut kms_options,
        startup: &mut startup,
        devices: &devices,
        poll: &poll,
        watchdog: &watchdog,
        kms: &mut kms,
        hdr: &mut hdr,
        headless: &mut headless,
        xserver: &mut xserver,
        profile: &mut profile,
        control: &control,
        screensaver: &mut screensaver,
        starts: &mut starts,
        greeter: &mut greeter,
        latency: &mut latency,
    }
    .serve()?;

    if let Some(ending) = greeter.as_ref().and_then(greeter::Greeter::started_stilra)
        && let Some(session) = kms.as_mut()
    {
        session.handoff(ending, &mut s);
    }

    drop(greeter);
    drop(kms);

    session::finish(&mut s, devices, restricted)
}

fn first_frame(
    (state, display): (&mut State, &mut Display<State>),
    mut kms: Option<&mut backend::kms::Session<'_>>,
    headless: &mut headless::Events,
    restricted: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(kms) = &mut kms {
        if !restricted && kms.inherit_link() {
            state.begin_login(&[state.outputs[0].id]);
        }

        kms.open_inputs(state)?;
        if !restricted && state.session.programs.wallpaper_wanted() {
            // Answer output binds queued during input setup before the cold draw.
            state.dispatch_clients(display)?;
            state.flush_client_events(display)?;
        }
    }

    let poll = state.sync.poll.clone();
    backend::initial_frame(state, kms, headless, &poll)?;
    stilra_trace::profile::instant!("wm-startup", [4, 0, 0, 0]);
    // Captures that waited for the initial frame were answered with it.
    state.flush_client_events(display)?;
    wm_core::phase::phase("initial-frame");
    wm_window::outputs::log_outputs(state);

    Ok(())
}

/// The process entry: parse the command line, start logging, then run.
pub(crate) fn entry() -> ExitCode {
    let options = crate::args::parse();

    let persistent = options
        .as_ref()
        .ok()
        .and_then(Option::as_ref)
        .is_some_and(|options| !options.kms_options.dry);
    let _logs = if persistent {
        stilra_log::init_session("wm")
    } else {
        stilra_log::init_stderr("wm")
    };

    match options.and_then(|options| options.map_or(Ok(()), run)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            stilra_log::fatal(error);
            ExitCode::FAILURE
        }
    }
}
