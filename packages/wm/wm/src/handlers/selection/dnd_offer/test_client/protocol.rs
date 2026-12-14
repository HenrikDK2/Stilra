//! Wire events and nonblocking transport for the two-client DND fixture.
use std::{collections::BTreeMap, os::unix::net::UnixStream};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
    backend::WaylandError,
    delegate_noop,
    protocol::{
        wl_compositor::WlCompositor, wl_data_device, wl_data_device_manager::WlDataDeviceManager,
        wl_data_offer::WlDataOffer, wl_data_source, wl_pointer, wl_registry, wl_seat::WlSeat,
        wl_surface::WlSurface,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceEvent {
    Dropped,
    Finished,
    Cancelled,
}

#[derive(Default)]
pub(super) struct Probe {
    globals: BTreeMap<String, u32>,
    pub press_serial: u32,
    pub enter_serial: u32,
    pub offer: Option<WlDataOffer>,
    pub drops: usize,
    pub events: Vec<SourceEvent>,
}

delegate_noop!(Probe: ignore WlCompositor);
delegate_noop!(Probe: ignore WlSurface);
delegate_noop!(Probe: ignore WlSeat);
delegate_noop!(Probe: ignore WlDataDeviceManager);
delegate_noop!(Probe: ignore WlDataOffer);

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

impl Dispatch<wl_pointer::WlPointer, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_pointer::Event::Button {
            serial,
            state: WEnum::Value(wl_pointer::ButtonState::Pressed),
            ..
        } = event
        {
            state.press_serial = serial;
        }
    }
}

impl Dispatch<wl_data_device::WlDataDevice, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &wl_data_device::WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::Enter { serial, id, .. } => {
                state.enter_serial = serial;
                state.offer = id;
            }
            wl_data_device::Event::Drop => state.drops += 1,
            _ => {}
        }
    }

    wayland_client::event_created_child!(Probe, wl_data_device::WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ())
    ]);
}

impl Dispatch<wl_data_source::WlDataSource, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &wl_data_source::WlDataSource,
        event: wl_data_source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_source::Event::DndDropPerformed => state.events.push(SourceEvent::Dropped),
            wl_data_source::Event::DndFinished => state.events.push(SourceEvent::Finished),
            wl_data_source::Event::Cancelled => state.events.push(SourceEvent::Cancelled),
            _ => {}
        }
    }
}

pub(super) struct Peer {
    connection: Connection,
    registry: wl_registry::WlRegistry,
    pub queue: EventQueue<Probe>,
    pub probe: Probe,
    pub surface: Option<WlSurface>,
    pub device: Option<wl_data_device::WlDataDevice>,
    pub source: Option<wl_data_source::WlDataSource>,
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
            surface: None,
            device: None,
            source: None,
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
                Err(error) => panic!("DND client dispatch failed: {error}"),
            }
        }
        self.queue.dispatch_pending(&mut self.probe).unwrap();
        self.connection.flush().unwrap();
    }
}
