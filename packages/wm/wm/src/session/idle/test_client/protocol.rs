//! Wire events and nonblocking transport for idle resource lifecycle tests.
use std::{collections::BTreeMap, os::unix::net::UnixStream};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
    backend::WaylandError,
    delegate_noop,
    protocol::{
        wl_compositor::WlCompositor, wl_output::WlOutput, wl_registry, wl_seat::WlSeat,
        wl_surface::WlSurface,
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

delegate_noop!(Probe: ignore WlCompositor);
delegate_noop!(Probe: ignore WlSurface);
delegate_noop!(Probe: ignore WlOutput);
delegate_noop!(Probe: ignore WlSeat);
delegate_noop!(Probe: ignore ExtIdleNotifierV1);
delegate_noop!(Probe: ignore ZwpIdleInhibitManagerV1);
delegate_noop!(Probe: ignore ZwpIdleInhibitorV1);
delegate_noop!(Probe: ignore ZwlrOutputPowerManagerV1);

impl Dispatch<wl_registry::WlRegistry, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
        {
            state.globals.insert(interface, name);
        }
    }
}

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

pub(super) struct Peer {
    connection: Connection,
    registry: wl_registry::WlRegistry,
    pub queue: EventQueue<Probe>,
    pub probe: Probe,
}

impl Peer {
    pub fn new(stream: UnixStream) -> Self {
        stream.set_nonblocking(true).unwrap();
        let connection = Connection::from_socket(stream).unwrap();
        let queue = connection.new_event_queue();
        let registry = connection.display().get_registry(&queue.handle(), ());
        Self {
            connection,
            registry,
            queue,
            probe: Probe::default(),
        }
    }

    pub fn bind<P: Proxy + 'static>(&self, version: u32) -> P
    where
        Probe: Dispatch<P, ()>,
    {
        self.registry.bind(
            self.probe.globals[P::interface().name],
            version,
            &self.queue.handle(),
            (),
        )
    }

    pub fn dispatch(&mut self) {
        self.connection.flush().unwrap();
        if let Some(guard) = self.queue.prepare_read() {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(error) => panic!("idle client dispatch failed: {error}"),
            }
        }
        self.queue.dispatch_pending(&mut self.probe).unwrap();
        self.connection.flush().unwrap();
    }
}
