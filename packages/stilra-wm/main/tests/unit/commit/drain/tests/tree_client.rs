//! Real synchronized surfaces with queued offsets and a stacking-order change.
use super::*;
use std::io;
use stilra_wlclient::noop_core;
use wayland_client::{Connection, Dispatch, QueueHandle, protocol::*};
use wayland_server::{Display, protocol::wl_surface::WlSurface};
use wm::internals::commit::subsurfaces::SubsurfacesStateOps as _;
use wm_buffer::staged::Update;
use wm_core::layout::Rect;
use wm_core::pixels::PixelStorage;
use wm_window::fence::set_export_supported;

#[derive(Default)]
struct Client {
    compositor: Option<wl_compositor::WlCompositor>,
    subcompositor: Option<wl_subcompositor::WlSubcompositor>,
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
                _ => {}
            }
        }
    }
}

noop_core!(
    Client: wl_compositor::WlCompositor, wl_subcompositor::WlSubcompositor, wl_surface::WlSurface,
    wl_subsurface::WlSubsurface
);

pub(super) struct TreeCase {
    _display: Display<State>,
    _connection: Connection,
    pub(super) state: State,
    pub(super) root: WlSurface,
    pub(super) child: WlSurface,
    pub(super) buffers: [wayland_server::protocol::wl_buffer::WlBuffer; 2],
    /// Held for the case's life: the kernel-export flag is process-wide.
    _serial: std::sync::MutexGuard<'static, ()>,
}

static EXPORT_FLAG: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl TreeCase {
    pub(super) fn new() -> Self {
        let serial = EXPORT_FLAG.lock().unwrap_or_else(|e| e.into_inner());
        set_export_supported(true);
        let (harness, socket) = stilra_journey::testing::PassHarness::new(false);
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
        let root = compositor.create_surface(&handle, ());
        let child = compositor.create_surface(&handle, ());
        let sub = client
            .subcompositor
            .as_ref()
            .unwrap()
            .get_subsurface(&child, &root, &handle, ());
        sub.set_position(7, 11);
        sub.place_below(&root);
        connection.flush().unwrap();
        display.dispatch_clients(&mut state).unwrap();
        let buffers = std::array::from_fn(|index| {
            state.surfaces[index]
                .obj
                .client()
                .unwrap()
                .create_resource::<wayland_server::protocol::wl_buffer::WlBuffer, _, State>(
                    &display.handle(),
                    1,
                    Image::unmapped_for_test(),
                )
                .unwrap()
        });
        for (index, buffer) in buffers.iter().enumerate() {
            let surface = &mut state.surfaces[index];
            surface.xwayland.role = index == 0;
            surface.mapped = true;
            surface.image.w = 8;
            surface.image.h = 4;
            surface.image.pixels = PixelStorage::new(128);
            surface.rect = Some(Rect::new(100, 50, 8, 4));
            surface.dma.current = Some(buffer.clone());
            surface.dma.replace_placeholder(true);
        }
        state
            .render
            .copier
            .prepare_with(|| Err(io::Error::other("injected copier refusal")))
            .unwrap_err();
        let root = state.surfaces[0].obj.clone();
        let child = state.surfaces[1].obj.clone();
        state.surfaces[1].staged.buffer = Update::Set(buffers[1].clone());
        state.commit(&child);
        state.surfaces[0].staged.buffer = Update::Set(buffers[0].clone());
        state.commit(&root);
        for surface in &mut state.surfaces {
            assert_eq!(surface.dma.queue_len(), 1);
            // Inject the old-device completion outcome, leaving the real tree
            // owner to apply and transfer its attachment's retry permission.
            surface.dma.queue.front_mut().unwrap().copy = CopyState::ReadyRetry;
        }
        Self {
            _display: display,
            _connection: connection,
            state,
            root,
            child,
            buffers,
            _serial: serial,
        }
    }
}
