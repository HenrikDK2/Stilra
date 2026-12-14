//! Real callback and presentation resources; renderer completion is injected by tests.
use super::State;
use std::io::ErrorKind;
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, backend::WaylandError, delegate_noop,
    protocol::*,
};
use wayland_protocols::wp::presentation_time::client::{wp_presentation, wp_presentation_feedback};
use wayland_server::Display;
use wm_core::layout::Rect;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Event {
    Sync(u8),
    Presented(u8, u64),
    Discarded(u8),
    Callback(u8),
}

#[derive(Default)]
struct Client {
    compositor: Option<wl_compositor::WlCompositor>,
    subcompositor: Option<wl_subcompositor::WlSubcompositor>,
    presentation: Option<wp_presentation::WpPresentation>,
    output: Option<wl_output::WlOutput>,
    events: Vec<Event>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for Client {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => state.compositor = Some(registry.bind(name, 6, queue, ())),
                "wl_subcompositor" => state.subcompositor = Some(registry.bind(name, 1, queue, ())),
                "wp_presentation" => state.presentation = Some(registry.bind(name, 2, queue, ())),
                "wl_output" => state.output = Some(registry.bind(name, 4, queue, ())),
                _ => {}
            }
        }
    }
}

delegate_noop!(Client: ignore wl_compositor::WlCompositor);
delegate_noop!(Client: ignore wl_subcompositor::WlSubcompositor);
delegate_noop!(Client: ignore wl_subsurface::WlSubsurface);
delegate_noop!(Client: ignore wl_surface::WlSurface);
delegate_noop!(Client: ignore wl_output::WlOutput);

impl Dispatch<wp_presentation::WpPresentation, ()> for Client {
    fn event(
        _: &mut Self,
        _: &wp_presentation::WpPresentation,
        event: wp_presentation::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_presentation::Event::ClockId { clk_id } = event {
            assert_eq!(clk_id, 1);
        }
    }
}

impl Dispatch<wp_presentation_feedback::WpPresentationFeedback, u8> for Client {
    fn event(
        state: &mut Self,
        _: &wp_presentation_feedback::WpPresentationFeedback,
        event: wp_presentation_feedback::Event,
        tag: &u8,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wp_presentation_feedback::Event::SyncOutput { .. } => {
                state.events.push(Event::Sync(*tag));
            }
            wp_presentation_feedback::Event::Presented {
                seq_hi,
                seq_lo,
                flags,
                ..
            } => {
                assert_eq!(
                    flags,
                    wayland_client::WEnum::Value(wp_presentation_feedback::Kind::empty())
                );
                let sequence = (u64::from(seq_hi) << 32) | u64::from(seq_lo);
                state.events.push(Event::Presented(*tag, sequence));
            }
            wp_presentation_feedback::Event::Discarded => {
                state.events.push(Event::Discarded(*tag));
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_callback::WlCallback, u8> for Client {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        tag: &u8,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.events.push(Event::Callback(*tag));
    }
}

pub(crate) struct Wire {
    display: Display<State>,
    connection: Connection,
    queue: EventQueue<Client>,
    client: Client,
    pub(crate) state: State,
    surfaces: Vec<wl_surface::WlSurface>,
    _subsurface: wl_subsurface::WlSubsurface,
}

impl Wire {
    pub(crate) fn new() -> Self {
        Self::with_surfaces(2)
    }

    pub(super) fn with_surfaces(count: usize) -> Self {
        assert!(count >= 2);
        let (harness, socket) = crate::testing::PassHarness::new(false);
        let (mut display, mut state) = harness.into_parts();
        let connection = Connection::from_socket(socket).unwrap();
        let mut queue = connection.new_event_queue::<Client>();
        let handle = queue.handle();
        let mut client = Client::default();
        connection.display().get_registry(&handle, ());
        connection.flush().unwrap();
        display.dispatch_clients(&mut state).unwrap();
        display.flush_clients().unwrap();
        queue.blocking_dispatch(&mut client).unwrap();
        let compositor = client.compositor.as_ref().unwrap();
        let surfaces: Vec<_> = (0..count)
            .map(|_| compositor.create_surface(&handle, ()))
            .collect();
        let subsurface = client.subcompositor.as_ref().unwrap().get_subsurface(
            &surfaces[1],
            &surfaces[0],
            &handle,
            (),
        );
        subsurface.set_position(32, 0);
        let mut wire = Self {
            display,
            connection,
            queue,
            client,
            state,
            surfaces,
            _subsurface: subsurface,
        };
        wire.pump();
        let output = wire.state.outputs[0].id;
        for (index, surface) in wire.state.surfaces.iter_mut().enumerate() {
            // Supply visible content without opening a renderer or client buffer.
            surface.mapped = true;
            surface.image_w = 16;
            surface.image_h = 16;
            surface.rect = Some(Rect::new(index as i32 * 32, 0, 16, 16));
            surface.output = Some(output);
        }
        wire
    }

    pub(crate) fn feedback(&self, index: usize, tag: u8) {
        self.client.presentation.as_ref().unwrap().feedback(
            &self.surfaces[index],
            &self.queue.handle(),
            tag,
        );
    }

    pub(crate) fn callback(&self, index: usize, tag: u8) {
        self.surfaces[index].frame(&self.queue.handle(), tag);
    }

    pub(crate) fn commit(&mut self, index: usize) {
        self.surfaces[index].commit();
        self.pump();
    }

    pub(crate) fn pump(&mut self) {
        self.connection.flush().unwrap();
        self.display.dispatch_clients(&mut self.state).unwrap();
        self.state.ready_dma();
        self.display.flush_clients().unwrap();
        if let Some(read) = self.queue.prepare_read() {
            match read.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == ErrorKind::WouldBlock => {}
                Err(error) => panic!("read presentation events: {error}"),
            }
        }
        self.queue.dispatch_pending(&mut self.client).unwrap();
    }

    pub(crate) fn events(&mut self) -> Vec<Event> {
        self.pump();
        std::mem::take(&mut self.client.events)
    }
}
