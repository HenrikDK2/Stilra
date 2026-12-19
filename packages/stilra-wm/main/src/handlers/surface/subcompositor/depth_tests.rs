//! H29: `wl_subcompositor.get_subsurface` must enforce total tree depth
//! (`ancestor_depth + descendant_depth <= MAX_SUBSURFACE_DEPTH`) and reject cycles.

use super::super::MAX_SUBSURFACE_DEPTH;
use crate::state::State;
use stilra_wlclient::noop_core;
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, protocol::*};
use wayland_server::Display;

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
    Client: wl_compositor::WlCompositor, wl_subcompositor::WlSubcompositor,
    wl_surface::WlSurface, wl_subsurface::WlSubsurface
);

struct SubRig {
    display: Display<State>,
    state: State,
    connection: Connection,
    queue: EventQueue<Client>,
    client: Client,
}

impl SubRig {
    fn new() -> Self {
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

        Self {
            display,
            state,
            connection,
            queue,
            client,
        }
    }

    fn surfaces(&self, count: usize) -> Vec<wl_surface::WlSurface> {
        let handle = self.queue.handle();
        let compositor = self.client.compositor.as_ref().unwrap();
        (0..count)
            .map(|_| compositor.create_surface(&handle, ()))
            .collect()
    }

    fn attach(&self, child: &wl_surface::WlSurface, parent: &wl_surface::WlSurface) {
        let handle = self.queue.handle();
        self.client
            .subcompositor
            .as_ref()
            .unwrap()
            .get_subsurface(child, parent, &handle, ());
    }

    fn pump(&mut self) -> Result<(), wayland_client::DispatchError> {
        self.connection.flush().unwrap();
        self.display.dispatch_clients(&mut self.state).unwrap();
        self.display.flush_clients().unwrap();
        crate::testing::wayland::dispatch_available(&mut self.queue, &mut self.client)
    }
}

#[stilra_unit::test]
fn bottom_up_subsurface_chaining_is_capped_at_max_depth() {
    let mut rig = SubRig::new();
    let surfaces = rig.surfaces(MAX_SUBSURFACE_DEPTH + 2);
    rig.pump().unwrap();

    // Build a chain of exactly MAX_SUBSURFACE_DEPTH edges bottom-up:
    // surfaces[0] under surfaces[1], surfaces[1] under surfaces[2], ...,
    // surfaces[MAX-1] under surfaces[MAX]. Every parent is a fresh root!
    for i in 0..MAX_SUBSURFACE_DEPTH {
        rig.attach(&surfaces[i], &surfaces[i + 1]);
    }
    rig.pump().unwrap();

    // Cap + 1: attaching surfaces[MAX] under surfaces[MAX + 1] creates depth MAX + 1.
    rig.attach(
        &surfaces[MAX_SUBSURFACE_DEPTH],
        &surfaces[MAX_SUBSURFACE_DEPTH + 1],
    );
    assert!(
        rig.pump().is_err(),
        "bottom-up chain exceeding MAX_SUBSURFACE_DEPTH must be rejected with BadParent"
    );
}

#[stilra_unit::test]
fn combining_two_subsurface_chains_over_max_depth_is_rejected() {
    let mut rig = SubRig::new();
    let half = MAX_SUBSURFACE_DEPTH / 2;
    let chain_a = rig.surfaces(half + 1);
    let chain_b = rig.surfaces(half + 1);
    rig.pump().unwrap();

    // chain_a has depth `half` (32 edges), chain_b has depth `half` (32 edges).
    for i in 0..half {
        rig.attach(&chain_a[i + 1], &chain_a[i]);
        rig.attach(&chain_b[i + 1], &chain_b[i]);
    }
    rig.pump().unwrap();

    // Attaching root of chain_b under leaf of chain_a creates depth 32 + 1 + 32 = 65 > 64.
    rig.attach(&chain_b[0], &chain_a[half]);
    assert!(
        rig.pump().is_err(),
        "joining two subtrees whose combined depth exceeds MAX_SUBSURFACE_DEPTH must fail"
    );
}

#[stilra_unit::test]
fn combining_two_subsurface_chains_at_exact_max_depth_succeeds() {
    let mut rig = SubRig::new();
    let half = MAX_SUBSURFACE_DEPTH / 2;
    let chain_a = rig.surfaces(half + 1);
    let chain_b = rig.surfaces(half);
    rig.pump().unwrap();

    // chain_a has depth 32, chain_b has depth 31 -> joining gives 32 + 1 + 31 = 64.
    for i in 0..half {
        rig.attach(&chain_a[i + 1], &chain_a[i]);
    }
    for i in 0..(half - 1) {
        rig.attach(&chain_b[i + 1], &chain_b[i]);
    }
    rig.pump().unwrap();

    rig.attach(&chain_b[0], &chain_a[half]);
    rig.pump().unwrap();
}

#[stilra_unit::test]
fn cyclic_subsurface_attachment_is_rejected() {
    let mut rig = SubRig::new();
    let surfaces = rig.surfaces(2);
    rig.pump().unwrap();

    rig.attach(&surfaces[1], &surfaces[0]);
    rig.pump().unwrap();

    rig.attach(&surfaces[0], &surfaces[1]);
    assert!(
        rig.pump().is_err(),
        "cyclic subsurface attachment must be rejected with BadParent"
    );
}
