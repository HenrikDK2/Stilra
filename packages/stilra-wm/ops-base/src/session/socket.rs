//! The Wayland listening socket; a panic removes it and its lock file.

use std::{ffi::OsStr, os::fd::AsFd, path::PathBuf};
use stilra_sys::event::Poll;
use wayland_server::{Display, ListeningSocket};

use wm_state::State;

pub fn open(
    requested: Option<String>,
    runtime: &OsStr,
    restricted: bool,
) -> Result<(Option<ListeningSocket>, String), Box<dyn std::error::Error>> {
    if restricted {
        return Ok((None, requested.unwrap_or_else(|| "stilra-greeter".into())));
    }

    let socket = bind(requested, runtime)?;
    let name = socket
        .socket_name()
        .and_then(OsStr::to_str)
        .unwrap_or_default()
        .into();
    Ok((Some(socket), name))
}

pub fn watch(
    poll: &Poll,
    socket: Option<&ListeningSocket>,
    display: &Display<State>,
    state: &State,
) -> std::io::Result<()> {
    if let Some(socket) = socket {
        poll.watch(socket.as_fd(), 1)?;
    }

    poll.watch(display.as_fd(), 2)?;
    poll.watch(state.session.programs.signals.as_fd(), 3)?;
    poll.watch(state.session.programs.signals.termination.as_fd(), 9)
}

/// Accepts every waiting client on `socket` into the display.
pub fn accept_clients(
    socket: &ListeningSocket,
    state: &State,
    handle: &mut wayland_server::DisplayHandle,
) -> Result<(), Box<dyn std::error::Error>> {
    loop {
        let client = match socket.accept() {
            Ok(Some(client)) => client,
            Ok(None) => break,
            Err(error) if stilra_sys::file_limit::exhausted(&error) => {
                // Client-reachable: drop the queued connection so the socket stops
                // reporting readiness, and keep the compositor.
                match stilra_sys::file_limit::shed(|| socket.accept()) {
                    Ok(true) => stilra_log::warn!("socket", "Out of descriptors: {error}"),
                    Ok(false) => {}
                    Err(_) => break,
                }

                continue;
            }
            Err(error) => {
                stilra_log::warn!("socket", "Cannot accept client: {error}");
                break;
            }
        };

        let mut origin = wm_capture::policy::Origin::new(&client, &state.consent.policy);
        origin.identify_panel(state.session.programs.panel_pid());
        origin.identify_notifications(state.session.programs.notifications_pid());
        if origin
            .pid
            .is_some_and(|pid| state.session.programs.png_writer(pid))
        {
            origin.identify_png_writer();
        }

        if let Err(error) = handle.insert_client(client, std::sync::Arc::new(origin)) {
            stilra_log::warn!("socket", "Cannot add client: {error}");
        }
    }

    Ok(())
}

/// Binds `name`, else the first free `wayland-N`, in `runtime`.
fn bind(
    name: Option<String>,
    runtime: &OsStr,
) -> Result<ListeningSocket, Box<dyn std::error::Error>> {
    let socket = if let Some(n) = name {
        ListeningSocket::bind(n)?
    } else {
        ListeningSocket::bind_auto("wayland", 1..64)?
    };
    let name = socket.socket_name().ok_or("bound socket has no name")?;
    let socket_path = PathBuf::from(runtime).join(name);
    let lock_path = socket_path.with_extension("lock");
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Best effort: the logger may be what panicked.
        std::fs::remove_file(&socket_path).ok();
        std::fs::remove_file(&lock_path).ok();
        previous(info);
    }));

    Ok(socket)
}
