//! Ordinary constraint and relative-pointer events over a private socket pair.
use std::{collections::BTreeMap, os::unix::net::UnixStream};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    backend::WaylandError,
    delegate_noop,
    protocol::{
        wl_compositor::WlCompositor, wl_pointer, wl_registry, wl_seat::WlSeat,
        wl_surface::WlSurface,
    },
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
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel::XdgToplevel, xdg_wm_base};

#[derive(Default)]
pub(super) struct Probe {
    globals: BTreeMap<String, u32>,
    pub constraints: Vec<bool>,
    pub relative: Vec<(f64, f64, f64, f64)>,
    pub motions: Vec<(f64, f64)>,
    pub leaves: usize,
}

delegate_noop!(Probe: ignore WlCompositor);
delegate_noop!(Probe: ignore WlSurface);
delegate_noop!(Probe: ignore WlSeat);
delegate_noop!(Probe: ignore XdgToplevel);
delegate_noop!(Probe: ignore manager::ZwpPointerConstraintsV1);
delegate_noop!(Probe: ignore relative_manager::ZwpRelativePointerManagerV1);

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

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Probe {
    fn event(
        _: &mut Self,
        object: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            object.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for Probe {
    fn event(
        _: &mut Self,
        object: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            object.ack_configure(serial);
        }
    }
}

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

pub(super) struct Peer {
    connection: Connection,
    pub queue: EventQueue<Probe>,
    registry: wl_registry::WlRegistry,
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
            queue,
            registry,
            probe: Probe::default(),
        }
    }

    pub fn bind<P: Proxy + 'static>(&self) -> P
    where
        Probe: Dispatch<P, ()>,
    {
        self.registry.bind(
            self.probe.globals[P::interface().name],
            if P::interface().name == "wl_seat" {
                5
            } else {
                1
            },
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
                Err(error) => panic!("constraint event dispatch failed: {error}"),
            }
        }
        self.queue.dispatch_pending(&mut self.probe).unwrap();
        self.connection.flush().unwrap();
    }
}
