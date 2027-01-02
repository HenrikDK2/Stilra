//! Wire events and nonblocking transport for idle resource lifecycle tests.
use std::collections::BTreeMap;
use stilra_journey::testing::peer::record_globals;
use stilra_wlclient::noop_core;
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum,
    protocol::{
        wl_compositor::WlCompositor, wl_output::WlOutput, wl_seat::WlSeat, wl_surface::WlSurface,
    },
};
use wayland_protocols::{
    ext::idle_notify::v1::client::{
        ext_idle_notification_v1, ext_idle_notifier_v1::ExtIdleNotifierV1,
    },
    wp::idle_inhibit::zv1::client::{
        zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1,
        zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
    },
};
use wayland_protocols_wlr::output_power_management::v1::client::{
    zwlr_output_power_manager_v1::ZwlrOutputPowerManagerV1, zwlr_output_power_v1,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Idled,
    Resumed,
}

#[derive(Default)]
pub(super) struct Probe {
    globals: BTreeMap<String, u32>,
    pub events: Vec<(u32, Event)>,
    pub power_modes: Vec<zwlr_output_power_v1::Mode>,
}

noop_core!(
    Probe: WlCompositor, WlSurface, WlOutput, WlSeat, ExtIdleNotifierV1, ZwpIdleInhibitManagerV1,
    ZwpIdleInhibitorV1, ZwlrOutputPowerManagerV1
);

record_globals!(Probe);

impl Dispatch<ext_idle_notification_v1::ExtIdleNotificationV1, u32> for Probe {
    fn event(
        state: &mut Self,
        _: &ext_idle_notification_v1::ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        token: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_idle_notification_v1::Event::Idled => state.events.push((*token, Event::Idled)),
            ext_idle_notification_v1::Event::Resumed => state.events.push((*token, Event::Resumed)),
            _ => {}
        }
    }
}

impl Dispatch<zwlr_output_power_v1::ZwlrOutputPowerV1, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &zwlr_output_power_v1::ZwlrOutputPowerV1,
        event: zwlr_output_power_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_output_power_v1::Event::Mode {
            mode: WEnum::Value(mode),
        } = event
        {
            state.power_modes.push(mode);
        }
    }
}

pub(super) type Peer = stilra_journey::testing::peer::Peer<Probe>;
