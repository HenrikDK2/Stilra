use crate::state::State;
use stilra_sys_display::drm::FlipEvent;
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, protocol::*};
use wayland_server::Display;
use wm_backend_kms::timing::*;
use wm_input::cursor::Source;
use wm_render::frame_callbacks::FrameCallbacksState as _;

#[derive(Default)]
struct Client {
    compositor: Option<wl_compositor::WlCompositor>,
    surfaces: Vec<wl_surface::WlSurface>,
    completed: Vec<usize>,
}

pub(crate) struct CursorClient {
    queue: EventQueue<Client>,
    client: Client,
}

impl CursorClient {
    pub(crate) fn assert_done(&mut self, display: &mut Display<State>, expected: &[usize]) {
        display.flush_clients().unwrap();
        self.receive();
        assert_eq!(self.client.completed, expected);
    }

    pub(crate) fn send_surface_request(&mut self) {
        let qh = self.queue.handle();
        let _surface = self
            .client
            .compositor
            .as_ref()
            .expect("bound compositor")
            .create_surface(&qh, ());
        self.queue.flush().unwrap();
    }

    pub(crate) fn send_frame_and_commit(&mut self, surface_index: usize, callback_id: usize) {
        let qh = self.queue.handle();
        let surface = &self.client.surfaces[surface_index];
        let _callback = surface.frame(&qh, callback_id);
        surface.commit();
        self.queue.flush().unwrap();
    }

    pub(crate) fn send_damage_frame_and_commit(
        &mut self,
        surface_index: usize,
        callback_id: usize,
    ) {
        let qh = self.queue.handle();
        let surface = &self.client.surfaces[surface_index];
        surface.damage_buffer(0, 0, 1, 1);
        let _callback = surface.frame(&qh, callback_id);
        surface.commit();
        self.queue.flush().unwrap();
    }

    // Both socket ends live on this thread. A roundtrip would wait for a
    // server that cannot dispatch the sync request until the wait ends.
    fn receive(&mut self) {
        crate::testing::wayland::dispatch_available(&mut self.queue, &mut self.client)
            .unwrap_or_else(|error| panic!("read cursor events: {error}"));
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for Client {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
            && interface == "wl_compositor"
        {
            state.compositor = Some(registry.bind(name, version.min(6), qh, ()));
        }
    }
}

wayland_client::delegate_noop!(Client: ignore wl_compositor::WlCompositor);
wayland_client::delegate_noop!(Client: ignore wl_surface::WlSurface);
impl Dispatch<wl_callback::WlCallback, usize> for Client {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        id: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.completed.push(*id);
    }
}

pub(crate) fn cursor_state() -> (Display<State>, State, CursorClient) {
    let (harness, client_sock) = crate::testing::PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let conn = Connection::from_socket(client_sock).unwrap();
    let queue = conn.new_event_queue();
    let qh = queue.handle();
    let mut client = CursorClient {
        queue,
        client: Client::default(),
    };

    let _registry = conn.display().get_registry(&qh, ());
    conn.flush().unwrap();
    display.dispatch_clients(&mut state).unwrap();
    display.flush_clients().unwrap();
    client.receive();

    let compositor = client.client.compositor.as_ref().unwrap().clone();

    // Only the first role-less surface is the current pointer image.
    // An unrelated role-less surface must stay throttled.
    for id in 0_usize..2 {
        let surface = compositor.create_surface(&qh, ());
        let _callback = surface.frame(&qh, id);
        surface.commit();
        client.client.surfaces.push(surface);
    }

    conn.flush().unwrap();
    display.dispatch_clients(&mut state).unwrap();

    let obj = state.surfaces[0].obj.clone();
    state.pointer.cursor.source = Some(Source {
        surface: Some(obj),
        hotspot: (0, 0),
    });
    assert_eq!(state.surfaces.len(), 2);

    for surface in &state.surfaces {
        assert_eq!(surface.frames.committed, 1);
        assert!(surface.rect.is_none());
    }

    (display, state, client)
}

/// Queues frame `seq` and lands its flip.
pub(crate) fn present(state: &mut State, seq: u32) {
    let event = FlipEvent {
        sequence: seq,
        seconds: 1,
        microseconds: 0,
        crtc: 0,
        user_data: seq.into(),
        page_flip: true,
    };

    submit_composed(state);
    complete(state, &event, 120_000, false);
}

#[stilra_unit::test]
fn cursor_surface_callbacks_complete_on_kms_flip_and_vblank() {
    let event = FlipEvent {
        sequence: 1,
        seconds: 1,
        microseconds: 0,
        crtc: 0,
        user_data: 1,
        page_flip: true,
    };

    let (mut display, mut state, mut client) = cursor_state();
    submit(&mut state, None);
    assert_eq!(state.surfaces[0].frames.submitted, 1);
    assert_eq!(state.surfaces[1].frames.submitted, 0);
    complete(&mut state, &event, 60_000, false);
    assert_eq!(state.surfaces[0].frames.committed, 0);
    assert!(state.surfaces[0].frames.callbacks.is_empty());
    assert_eq!(state.surfaces[1].frames.committed, 1);
    client.assert_done(&mut display, &[0]);

    let (mut display, mut state, mut client) = cursor_state();
    let event = FlipEvent {
        page_flip: false,
        ..event
    };

    submit_callback_vblank(&mut state, None);
    assert_eq!(state.surfaces[0].frames.vblank, 1);
    assert_eq!(state.surfaces[1].frames.vblank, 0);
    complete_callback_vblank(&mut state, &event);
    assert_eq!(state.surfaces[0].frames.committed, 0);
    assert!(state.surfaces[0].frames.callbacks.is_empty());
    assert_eq!(state.surfaces[1].frames.committed, 1);
    client.assert_done(&mut display, &[0]);
}

#[stilra_unit::test]
fn callback_vblank_and_submit_reuse_precomputed_occlusion_without_rescanning() {
    use wm_core::layout::Rect;

    let (_display, mut state, _client) = cursor_state();
    state.pointer.cursor.source = None;

    for (index, surface) in state.surfaces.iter_mut().enumerate() {
        surface.rect = Some(Rect::new(0, 0, 16, 16));
        surface.image.w = 16;
        surface.image.h = 16;
        surface.image.alpha = false;
        surface.decoration.border = false;
        surface.order.layer = index as i8;
        surface.order.root = None;
    }

    let check = state
        .pending_callback_check()
        .expect("visible covering surface has callbacks");
    assert!(check.callbacks_only);
    assert_eq!(check.hidden.as_deref(), Some(&[state.surfaces[0].id][..]));

    // Clear cache before arming vblank; if `submit_callback_vblank` rescanned
    // `occluded_ids()`, the cache would be repopulated.
    state.callbacks.occlusion.cached.take();
    submit_callback_vblank(&mut state, check.hidden);
    assert!(!state.callbacks.occlusion.cached.borrow().is_some());
    assert_eq!(state.surfaces[0].frames.vblank, 0);
    assert_eq!(state.surfaces[1].frames.vblank, 1);

    // Same single-scan reuse when falling through to `timing::submit`.
    cancel_callback_vblank(&mut state);
    let check = state
        .pending_callback_check()
        .expect("visible covering surface still waiting");
    state.callbacks.occlusion.cached.take();
    submit(&mut state, check.hidden);
    assert!(!state.callbacks.occlusion.cached.borrow().is_some());
    assert_eq!(state.surfaces[0].frames.submitted, 0);
    assert_eq!(state.surfaces[1].frames.submitted, 1);
}
