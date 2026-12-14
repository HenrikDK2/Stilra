//! A real toplevel configure recipient; pixel residency is supplied without a GPU.
use super::State;
use crate::state::PixelStorage;
use std::io::ErrorKind;
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, backend::WaylandError, delegate_noop,
    protocol::*,
};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};
use wayland_server::Display;
use wm_core::layout::Rect;

pub(super) const WIDTH: i32 = 16;
pub(super) const HEIGHT: i32 = 8;
pub(super) const BYTES: usize = WIDTH as usize * HEIGHT as usize * 4;

#[derive(Debug)]
pub(super) struct Configure {
    pub serial: u32,
    pub size: (i32, i32),
    pub states: Vec<u8>,
}

#[derive(Default)]
struct Client {
    compositor: Option<wl_compositor::WlCompositor>,
    shell: Option<xdg_wm_base::XdgWmBase>,
    pending: (i32, i32, Vec<u8>),
    configures: Vec<Configure>,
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
                "xdg_wm_base" => state.shell = Some(registry.bind(name, 1, queue, ())),
                _ => {}
            }
        }
    }
}

delegate_noop!(Client: ignore wl_compositor::WlCompositor);
delegate_noop!(Client: ignore wl_surface::WlSurface);

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Client {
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

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for Client {
    fn event(
        state: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_toplevel::Event::Configure {
            width,
            height,
            states,
        } = event
        {
            state.pending = (width, height, states);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for Client {
    fn event(
        state: &mut Self,
        object: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            state.configures.push(Configure {
                serial,
                size: (state.pending.0, state.pending.1),
                states: state.pending.2.clone(),
            });
            object.ack_configure(serial);
        }
    }
}

pub(super) struct Wire {
    display: Display<State>,
    connection: Connection,
    queue: EventQueue<Client>,
    client: Client,
    pub(super) state: State,
    _surfaces: [wl_surface::WlSurface; 2],
    _xdg: xdg_surface::XdgSurface,
    _top: xdg_toplevel::XdgToplevel,
}

impl Wire {
    pub(super) fn new() -> Self {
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
        let surfaces = std::array::from_fn(|_| compositor.create_surface(&handle, ()));
        let xdg = client
            .shell
            .as_ref()
            .unwrap()
            .get_xdg_surface(&surfaces[0], &handle, ());
        let top = xdg.get_toplevel(&handle, ());
        let mut wire = Self {
            display,
            connection,
            queue,
            client,
            state,
            _surfaces: surfaces,
            _xdg: xdg,
            _top: top,
        };
        wire.pump();
        for (index, surface) in wire.state.surfaces.iter_mut().enumerate() {
            surface.mapped = true;
            surface.image_w = WIDTH;
            surface.image_h = HEIGHT;
            surface.rect = Some(Rect::new(index as i32 * 32, 0, WIDTH, HEIGHT));
            surface.pixels = PixelStorage::new(BYTES);
            surface.pixels.fill(if index == 0 { 0x31 } else { 0x64 });
        }
        let surface = &mut wire.state.surfaces[0];
        surface.configured = Some((WIDTH, HEIGHT, true, false));
        surface.next_configure = None;
        surface.resend_configure = true;
        wire.state.flush_configures();
        wire
    }

    pub(super) fn make_lazy(&mut self) {
        let surface = &mut self.state.surfaces[0];
        surface.lazy = true;
        surface.pixels = PixelStorage::default();
        surface.row_hashes = vec![19; HEIGHT as usize];
        // No recovery buffer remains: the real lost-pixel owner must ask the role to repaint.
        assert!(!surface.pixels_lost);
    }

    fn pump(&mut self) {
        self.connection.flush().unwrap();
        self.display.dispatch_clients(&mut self.state).unwrap();
        self.display.flush_clients().unwrap();
        if let Some(read) = self.queue.prepare_read() {
            match read.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == ErrorKind::WouldBlock => {}
                Err(error) => panic!("read replacement configure: {error}"),
            }
        }
        self.queue.dispatch_pending(&mut self.client).unwrap();
    }

    pub(super) fn configures(&mut self) -> Vec<Configure> {
        self.pump();
        std::mem::take(&mut self.client.configures)
    }
}
