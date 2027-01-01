use crate::handlers::cleanup::LifecycleCleanupState as _;
use crate::handlers::pass::PassState as _;
use crate::input::input_devices::source::DeviceSourceState as _;
use crate::session::idle::evaluate::IdleEvaluateState as _;
use crate::session::spawn::SessionSpawnState as _;
pub(crate) mod autostart;
pub(crate) mod idle;
pub(crate) use wm_ops_base::session::notice;
pub(crate) use wm_ops_base::session::socket;
pub(crate) mod spawn;
mod state;
pub(crate) use state::SessionState;
pub(crate) use wm_session_api::{greeter, latency};

use crate::xwayland::XwmState;
use std::io::{
    Write, {self},
};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::Path;

use stilra_config::WatchedConfig;
use stilra_sys::event::Poll;
use wayland_server::{Display, DisplayHandle, ListeningSocket};

use crate::State;
use idle::screensaver::ScreenSaver;

/// Says that clients can connect; returns the launcher when it started this process. It
/// answers there once the programs of the session can be started.
pub(crate) fn ready(
    socket_name: &str,
    xserver: Option<&crate::xwayland::Server>,
) -> io::Result<(latency::Latency, Option<UnixStream>)> {
    let latency = latency::Latency::start(crate::backend::kms::frame_trace::latency_grant);

    if std::env::var_os("STILRA_SESSION_READY").is_some() {
        // The launcher gives wm one end of a private socket as stdin.
        let mut channel = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
        let mut message = Vec::new();

        if let Some(xserver) = xserver {
            message.extend_from_slice(xserver.display.as_bytes());
            message.push(0);
            message.extend_from_slice(xserver.authority().as_os_str().as_encoded_bytes());
        }

        message.push(b'\n');
        channel.write_all(&message)?;

        return Ok((latency, Some(channel)));
    }

    println!("{socket_name}");
    io::stdout().flush()?;

    Ok((latency, None))
}

/// Start Xwayland for a client on its listening socket; a failure rejects the client.
/// Reserves the X display unless Xwayland is off.
pub(crate) fn reserve_x11(
    mode: crate::xwayland::Mode,
    runtime: &std::ffi::OsStr,
    headless: bool,
) -> io::Result<Option<crate::xwayland::Server>> {
    if mode == crate::xwayland::Mode::Off {
        return Ok(None);
    }

    let (tmp, runtime) = (Path::new("/tmp"), Path::new(runtime));
    crate::xwayland::Server::reserve(tmp, runtime, headless).map(Some)
}

/// Listens on the reserved X display and, when `mode` is on, starts Xwayland.
pub(crate) fn start_x11(
    xserver: &mut Option<crate::xwayland::Server>,
    mode: crate::xwayland::Mode,
    poll: &Poll,
    state: &State,
    handle: &mut DisplayHandle,
) -> io::Result<()> {
    if let Some(server) = xserver {
        server.listen(poll)?;

        if mode == crate::xwayland::Mode::On {
            server.start(
                poll,
                &state.session.programs.signals,
                handle,
                &crate::xwayland::launch(),
            )?;
        }
    }

    Ok(())
}

/// Suspend on idle: never for the greeter; on headless only with a test logind.
pub(crate) fn suspend_enabled(restricted: bool, backend: &str) -> bool {
    !restricted
        && (backend != "headless"
            || stilra_sys::fixture_var!("WM_TEST_LOGIND").is_some()
                && std::env::var_os("DBUS_SYSTEM_BUS_ADDRESS").is_some())
}

pub(crate) fn xwayland_listener(
    xserver: &mut crate::xwayland::Server,
    poll: &Poll,
    state: &State,
    handle: &mut DisplayHandle,
) {
    if let Err(error) = xserver.start(
        poll,
        &state.session.programs.signals,
        handle,
        &crate::xwayland::launch(),
    ) {
        stilra_log::warn!("app", "Xwayland startup failed: {error}");
        xserver.reject_pending();
    }
}

pub(crate) fn finish(
    state: &mut State,
    devices: Option<std::cell::RefCell<crate::backend::kms::devices::Devices>>,
    restricted: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    state.session.programs.stop_portal();
    state.diagnostics.frames.report();

    if restricted && let Some(devices) = devices {
        devices.into_inner().release()?;
    }

    state.trace.write()?;
    Ok(())
}

pub(crate) fn signal(
    state: &mut State,
    poll: &Poll,
    greeter: &mut Option<greeter::Greeter>,
    xserver: &mut Option<crate::xwayland::Server>,
    headless: &mut crate::backend::headless::Events,
    unmanaged: bool,
) -> Result<bool, Box<dyn std::error::Error>> {
    match state.session.programs.signals.read()? {
        (12, _) if unmanaged => state.session.exit = true,
        (17, _) => {
            if let Some(greeter) = greeter {
                return Ok(greeter.exited()?);
            }

            state.reap_programs();

            if let Some(server) = xserver {
                server.reap(&mut XwmState(state), poll)?;
            }
        }
        (10, _) if unmanaged => headless.request_dump(),
        _ => {}
    }

    Ok(false)
}

pub(crate) fn watch(
    state: &mut State,
    poll: &Poll,
    config: Option<&WatchedConfig>,
    socket: Option<&ListeningSocket>,
    display: &Display<State>,
) -> std::io::Result<Option<ScreenSaver>> {
    state.overlays.notice.watch(poll, config)?;
    state.open_fake_input(poll)?;
    state.watch_timers(poll)?;
    let screensaver = (!state.session.greeter)
        .then(|| ScreenSaver::open(poll).ok())
        .flatten();
    socket::watch(poll, socket, display, state)?;

    Ok(screensaver)
}

pub(crate) fn boot_portal(
    state: &mut State,
    poll: &Poll,
    display: &mut DisplayHandle,
    config: Option<&Path>,
) -> std::io::Result<()> {
    if state.session.greeter {
        return Ok(());
    }

    // The portal connects before any public client is accepted.
    state.session.programs.boot_portal(poll, display, config)
}

/// Accepts the clients already waiting on the socket and answers their first requests.
///
/// Runs after the portal and every global exist (the portal connects before any public
/// client) and before the first frame, so a modeset or compose does not delay clients.
pub(crate) fn serve_early(
    display: &mut Display<State>,
    state: &mut State,
    handle: &mut DisplayHandle,
    socket: Option<&ListeningSocket>,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(socket) = socket {
        socket::accept_clients(socket, state, handle)?;
    }

    state.dispatch_clients(display)?;
    state.flush_client_events(display)?;
    crate::diagnostics::phase("served-early");

    Ok(())
}
