//! Ordinary constraint and relative-pointer events over a private socket pair.
use std::collections::BTreeMap;
use stilra_journey::testing::peer::record_globals;
use stilra_wlclient::{noop_core, xdg_ack, xdg_ping};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{wl_compositor::WlCompositor, wl_pointer, wl_seat::WlSeat, wl_surface::WlSurface},
};
pub(super) use wayland_protocols::wp::{
    pointer_constraints::zv1::client::{
        zwp_confined_pointer_v1 as confined, zwp_locked_pointer_v1 as locked,
        zwp_pointer_constraints_v1 as manager,
    },
    relative_pointer::zv1::client::{
        zwp_relative_pointer_manager_v1 as relative_manager, zwp_relative_pointer_v1 as relative,
    },
};
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;

#[derive(Default)]
pub(super) struct Probe {
    globals: BTreeMap<String, u32>,
    pub constraints: Vec<bool>,
    pub relative: Vec<(f64, f64, f64, f64)>,
    pub motions: Vec<(f64, f64)>,
    pub leaves: usize,
}

noop_core!(
    Probe: WlCompositor, WlSurface, WlSeat, XdgToplevel, manager::ZwpPointerConstraintsV1,
    relative_manager::ZwpRelativePointerManagerV1
);

record_globals!(Probe);

xdg_ping!(Probe);

xdg_ack!(Probe);

impl Dispatch<locked::ZwpLockedPointerV1, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &locked::ZwpLockedPointerV1,
        event: locked::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            locked::Event::Locked => state.constraints.push(true),
            locked::Event::Unlocked => state.constraints.push(false),
            _ => {}
        }
    }
}

impl Dispatch<confined::ZwpConfinedPointerV1, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &confined::ZwpConfinedPointerV1,
        event: confined::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            confined::Event::Confined => state.constraints.push(true),
            confined::Event::Unconfined => state.constraints.push(false),
            _ => {}
        }
    }
}

impl Dispatch<relative::ZwpRelativePointerV1, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &relative::ZwpRelativePointerV1,
        event: relative::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let relative::Event::RelativeMotion {
            dx,
            dy,
            dx_unaccel,
            dy_unaccel,
            ..
        } = event
        {
            state.relative.push((dx, dy, dx_unaccel, dy_unaccel));
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                state.motions.push((surface_x, surface_y));
            }
            wl_pointer::Event::Leave { .. } => state.leaves += 1,
            _ => {}
        }
    }
}

pub(super) type Peer = stilra_journey::testing::peer::Peer<Probe>;
