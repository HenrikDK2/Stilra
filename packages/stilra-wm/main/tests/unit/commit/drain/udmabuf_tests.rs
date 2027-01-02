//! H28: mapped dma-buf (`udmabuf`) commits with unsignaled fences must arm the 1s
//! timeout and count toward `FENCED_PER_CLIENT` (128).
use wm::internals::commit::drain::DrainStateOps as _;

use std::sync::Arc;
use stilra_sys_display::drm::syncobj::Timeline;
use wayland_client::{Connection, Dispatch, QueueHandle, protocol::*};
use wayland_server::Resource;
use wayland_server::{Display, protocol::wl_buffer::WlBuffer};
use wm::internals::commit::dmabuf::fence::DmabufFenceStateOps as _;
use wm_buffer::dmabuf::Image;
use wm_buffer::staged::Update;
use wm_state::State;
use wm_surface_proto::dmabuf_fence::FENCED_PER_CLIENT;
use wm_window::fence::DmabufFenceAcquireStateOps as _;

#[derive(Default)]
struct Client {
    compositor: Option<wl_compositor::WlCompositor>,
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
            && interface == "wl_compositor"
        {
            state.compositor = Some(registry.bind(name, 6, queue, ()));
        }
    }
}

stilra_wlclient::noop_core!(Client: wl_compositor::WlCompositor, wl_surface::WlSurface);

struct UdmabufRig {
    display: Display<State>,
    connection: Connection,
    state: State,
    _surfaces: Vec<wl_surface::WlSurface>,
}

impl UdmabufRig {
    fn new(surface_count: usize) -> Self {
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
        let surfaces: Vec<_> = (0..surface_count)
            .map(|_| compositor.create_surface(&handle, ()))
            .collect();
        connection.flush().unwrap();
        display.dispatch_clients(&mut state).unwrap();
        assert_eq!(state.surfaces.len(), surface_count);

        Self {
            display,
            connection,
            state,
            _surfaces: surfaces,
        }
    }

    fn mapped_buffer(&self, surface_index: usize) -> WlBuffer {
        let mut image = Image::unmapped_for_test();
        let size = image.stride * image.height as usize;
        image.fd.set_len(size as u64).unwrap();
        image.map = Some(stilra_sys::memory::Mapping::new(&image.fd, size).unwrap());
        assert!(image.map.is_some());

        self.state.surfaces[surface_index]
            .obj
            .client()
            .unwrap()
            .create_resource::<WlBuffer, _, State>(&self.display.handle(), 1, image)
            .unwrap()
    }

    fn commit_fenced_udmabuf(
        &mut self,
        surface_index: usize,
        buffer: &WlBuffer,
        timeline: &Arc<Timeline>,
        point: u64,
    ) -> bool {
        let surface = &mut self.state.surfaces[surface_index];
        surface.staged.buffer = Update::Set(buffer.clone());
        let sync = surface.sync.get_or_insert_with(Default::default);
        sync.pending.acquire = Some(wm_window::syncobj::Point::new(timeline.clone(), point));
        self.state.defer_dma(surface_index, None, None)
    }
}

#[stilra_unit::test]
fn udmabuf_unsignaled_fence_arms_timeout_and_times_out_cleanly() {
    let mut rig = UdmabufRig::new(1);
    let buffer = rig.mapped_buffer(0);
    let (timeline, _fake) = Timeline::fake();
    let timeline = Arc::new(timeline);

    assert!(rig.commit_fenced_udmabuf(0, &buffer, &timeline, 1));
    assert_eq!(rig.state.surfaces[0].dma.queue.len(), 1);
    assert_eq!(rig.state.fenced_commits(0), 1);

    let head = rig.state.surfaces[0].dma.queue.front().unwrap();
    assert!(head.fence.is_some(), "unsignaled fence keeps commit queued");
    assert!(
        head.fence_timeout.is_some(),
        "udmabuf fenced commit must arm 1s fence timeout"
    );

    // Expire timeout and verify ready_dma drops the stuck fence and applies.
    head.fence_timeout.as_ref().unwrap().set(1).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    rig.state.ready_dma();

    assert!(
        rig.state.surfaces[0].dma.queue.is_empty(),
        "timed-out udmabuf commit must apply instead of wedging forever"
    );
    assert!(rig.state.surfaces[0].dma.writes_dropped);
}

#[stilra_unit::test]
fn udmabuf_fenced_commits_enforce_per_client_cap_and_reject_cap_plus_one() {
    let mut rig = UdmabufRig::new(3);
    let buffer = rig.mapped_buffer(0);
    let (timeline, _fake) = Timeline::fake();
    let timeline = Arc::new(timeline);

    // Fill exactly FENCED_PER_CLIENT (128) across surfaces 0 and 1 (64 each).
    for i in 0..FENCED_PER_CLIENT {
        let surface_index = i / 64;
        assert!(rig.commit_fenced_udmabuf(surface_index, &buffer, &timeline, (i + 1) as u64));
    }

    assert_eq!(rig.state.fenced_commits(2), FENCED_PER_CLIENT);
    assert!(rig.state.surfaces[2].dma.queue.is_empty());

    // Cap + 1 on surface 2 must be rejected without enqueuing and post protocol error.
    assert!(rig.commit_fenced_udmabuf(2, &buffer, &timeline, (FENCED_PER_CLIENT + 1) as u64));
    assert!(
        rig.state.surfaces[2].dma.queue.is_empty(),
        "cap + 1 fenced udmabuf commit must not enqueue"
    );
    assert_eq!(rig.state.fenced_commits(2), FENCED_PER_CLIENT);

    rig.display.flush_clients().unwrap();
    let mut queue = rig.connection.new_event_queue::<Client>();
    let mut client = Client::default();
    assert!(
        stilra_journey::testing::wayland::dispatch_available(&mut queue, &mut client).is_err(),
        "cap + 1 fenced udmabuf commit must disconnect client with protocol error"
    );
}
