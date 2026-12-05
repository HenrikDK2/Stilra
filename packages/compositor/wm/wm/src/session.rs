pub(crate) mod autostart;
pub(crate) mod greeter;
pub(crate) mod idle;
pub(crate) mod socket;
pub(crate) mod spawn;

use std::path::Path;

use stilra_config::WatchedConfig;
use stilra_sys::event::Poll;
use wayland_server::{Display, DisplayHandle, ListeningSocket};

use crate::State;
use idle::screensaver::ScreenSaver;

pub(crate) fn watch(
    state: &mut State,
    poll: &Poll,
    config: Option<&WatchedConfig>,
    socket: Option<&ListeningSocket>,
    display: &Display<State>,
) -> std::io::Result<Option<ScreenSaver>> {
    state.notice.watch(poll, config)?;
    state.open_fake_input(poll)?;
    state.watch_timers(poll)?;
    let screensaver = (!state.greeter)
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
    if state.greeter {
        return Ok(());
    }

    // The portal connects before any public client is accepted.
    state.programs.boot_portal(poll, display, config)
}
