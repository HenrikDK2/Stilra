//! `xdg_system_bell_v1`: a client rings the system bell.
//!
//! wm has no sound or flash of its own: it traces the ring and starts the
//! `bell` command from the config, if one is set (see `Programs::ring_bell`).
use super::*;
use crate::trace::Event;
use wayland_protocols::xdg::system_bell::v1::server::xdg_system_bell_v1 as bell;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, bell::XdgSystemBellV1, _>(1, ());
}

global!(bell::XdgSystemBellV1);

requests!(
    bell::XdgSystemBellV1,
    (),
    |state, _object, req, _data, _init| {
        let bell::Request::Ring { surface } = req else {
            return;
        };

        let surface = surface.and_then(|surface| state.surface_mut(&surface).map(|s| s.id));
        state.trace.push(Event::Protocol(
            super::protocol_trace::ProtocolEvent::Bell { surface },
        ));

        if let Err(error) = state.programs.ring_bell() {
            eprintln!("wm: bell command failed: {error}");
        }
    }
);
