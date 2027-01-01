//! M28: `wl_subsurface.place_above`/`place_below` must reject non-siblings with
//! `BadSurface` and apply multi-sibling stacking updates in request order.

use crate::commit::dmabuf::fence::ready::DmabufFenceReadyStateOps as _;
use crate::state::State;
use stilra_wlclient::noop_core;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, protocol::*};
use wayland_server::{Display, Resource};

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

struct PlaceRig {
    display: Display<State>,
    state: State,
    connection: Connection,
    queue: EventQueue<Client>,
    client: Client,
}

impl PlaceRig {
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

    fn sync(&mut self) -> Result<(), wayland_client::backend::WaylandError> {
        self.connection.flush()?;
        self.display.dispatch_clients(&mut self.state).unwrap();
        self.display.flush_clients().unwrap();
        if let Some(guard) = self.connection.prepare_read() {
            let _ = guard.read();
        }
        self.queue.dispatch_pending(&mut self.client).unwrap();
        self.connection.protocol_error().map_or(Ok(()), |err| {
            Err(wayland_client::backend::WaylandError::Protocol(err))
        })
    }

    fn surface(&self) -> wl_surface::WlSurface {
        self.client
            .compositor
            .as_ref()
            .unwrap()
            .create_surface(&self.queue.handle(), ())
    }

    fn subsurface(
        &self,
        child: &wl_surface::WlSurface,
        parent: &wl_surface::WlSurface,
    ) -> wl_subsurface::WlSubsurface {
        self.client.subcompositor.as_ref().unwrap().get_subsurface(
            child,
            parent,
            &self.queue.handle(),
            (),
        )
    }
}

#[stilra_unit::test]
fn place_above_rejects_non_sibling_with_bad_surface() {
    let mut rig = PlaceRig::new();
    let parent = rig.surface();
    let child = rig.surface();
    let unrelated = rig.surface();
    let sub = rig.subsurface(&child, &parent);
    assert!(rig.sync().is_ok());

    sub.place_above(&unrelated);
    let err = rig.sync().expect_err("non-sibling must raise BadSurface");
    assert!(matches!(
        err,
        wayland_client::backend::WaylandError::Protocol(p)
            if p.code == wl_subsurface::Error::BadSurface as u32
    ));
}

#[stilra_unit::test]
fn multi_sibling_place_requests_apply_in_request_order() {
    let mut rig = PlaceRig::new();
    let parent = rig.surface();
    let a = rig.surface();
    let b = rig.surface();
    let sub_a = rig.subsurface(&a, &parent);
    let sub_b = rig.subsurface(&b, &parent);
    assert!(rig.sync().is_ok());

    // Initial order: [parent, a, b].
    // Request 1: b below parent -> [b, parent, a]
    // Request 2: a below b -> [a, b, parent]
    // Without request-order sorting, iterating surfaces [a, b] would apply a below b first
    // (leaving [parent, a, b]) and then b below parent (giving [b, parent, a]).
    sub_b.place_below(&parent);
    sub_a.place_below(&b);
    parent.commit();
    assert!(rig.sync().is_ok());
    rig.state.ready_dma();

    let pos = |target: &wl_surface::WlSurface| {
        rig.state
            .surfaces
            .iter()
            .position(|s| s.obj.id().protocol_id() == target.id().protocol_id())
            .unwrap()
    };
    assert!(pos(&a) < pos(&b));
    assert!(pos(&b) < pos(&parent));
}

impl PlaceRig {
    fn index(&self, target: &wl_surface::WlSurface) -> usize {
        self.state
            .surfaces
            .iter()
            .position(|s| s.obj.id().protocol_id() == target.id().protocol_id())
            .unwrap()
    }
}

#[stilra_unit::test]
fn repeating_a_place_keeps_intervening_sibling_effects_until_commit() {
    let mut rig = PlaceRig::new();
    let parent = rig.surface();
    let a = rig.surface();
    let b = rig.surface();
    let sub_a = rig.subsurface(&a, &parent);
    let sub_b = rig.subsurface(&b, &parent);
    sub_a.place_below(&parent);
    sub_b.place_below(&a);
    sub_a.place_above(&parent);
    assert!(rig.sync().is_ok());
    assert!(rig.index(&parent) < rig.index(&a) && rig.index(&a) < rig.index(&b));
    parent.commit();
    assert!(rig.sync().is_ok());
    rig.state.ready_dma();
    assert!(rig.index(&b) < rig.index(&parent) && rig.index(&parent) < rig.index(&a));
}

#[stilra_unit::test]
fn destroying_an_anchor_preserves_the_remaining_placement() {
    let mut rig = PlaceRig::new();
    let parent = rig.surface();
    let a = rig.surface();
    let b = rig.surface();
    let sub_a = rig.subsurface(&a, &parent);
    let sub_b = rig.subsurface(&b, &parent);
    sub_a.place_below(&parent);
    sub_b.place_below(&a);
    sub_a.destroy();
    a.destroy();
    parent.commit();
    assert!(rig.sync().is_ok());
    rig.state.ready_dma();
    assert!(rig.index(&b) < rig.index(&parent));
}

#[stilra_unit::test]
fn synchronized_parent_keeps_order_across_many_interleaved_requests() {
    let mut rig = PlaceRig::new();
    let root = rig.surface();
    let parent = rig.surface();
    let a = rig.surface();
    let b = rig.surface();
    let _sub_parent = rig.subsurface(&parent, &root);
    let sub_a = rig.subsurface(&a, &parent);
    let sub_b = rig.subsurface(&b, &parent);
    for _ in 0..64 {
        sub_a.place_below(&parent);
        sub_b.place_below(&a);
        sub_a.place_above(&parent);
    }
    parent.commit();
    assert!(rig.sync().is_ok());
    rig.state.ready_dma();
    assert!(rig.index(&parent) < rig.index(&b));
    root.commit();
    assert!(rig.sync().is_ok());
    rig.state.ready_dma();
    assert!(rig.index(&b) < rig.index(&parent) && rig.index(&parent) < rig.index(&a));
}

#[stilra_unit::test]
fn queued_commits_build_on_the_last_requested_order() {
    let mut rig = PlaceRig::new();
    let parent = rig.surface();
    let a = rig.surface();
    let b = rig.surface();
    let sub_a = rig.subsurface(&a, &parent);
    let sub_b = rig.subsurface(&b, &parent);
    sub_b.place_below(&parent);
    parent.commit();
    sub_a.place_above(&parent);
    parent.commit();
    assert!(rig.sync().is_ok());
    rig.state.ready_dma();
    assert!(rig.index(&b) < rig.index(&parent) && rig.index(&parent) < rig.index(&a));
}
#[stilra_unit::test]
fn nested_subsurface_placement_does_not_reorder_its_uncle() {
    let mut rig = PlaceRig::new();
    let parent = rig.surface();
    let a = rig.surface();
    let b = rig.surface();
    let c = rig.surface();
    let _sub_a = rig.subsurface(&a, &parent);
    let _sub_b = rig.subsurface(&b, &parent);
    let sub_c = rig.subsurface(&c, &a);
    sub_c.place_below(&a);
    a.commit();
    parent.commit();
    assert!(rig.sync().is_ok());
    rig.state.ready_dma();
    assert!(rig.index(&parent) < rig.index(&c) && rig.index(&c) < rig.index(&a));
    assert!(rig.index(&a) < rig.index(&b));
}

#[stilra_unit::test]
fn moving_a_branch_keeps_its_below_parent_child_with_it() {
    let mut rig = PlaceRig::new();
    let p = rig.surface();
    let a = rig.surface();
    let b = rig.surface();
    let c = rig.surface();
    let sa = rig.subsurface(&a, &p);
    let _sb = rig.subsurface(&b, &p);
    let sc = rig.subsurface(&c, &a);
    sc.place_below(&a);
    a.commit();
    p.commit();
    assert!(rig.sync().is_ok());
    rig.state.ready_dma();
    sa.place_above(&b);
    p.commit();
    assert!(rig.sync().is_ok());
    rig.state.ready_dma();
    assert!(rig.index(&p) < rig.index(&b));
    assert!(rig.index(&b) < rig.index(&c) && rig.index(&c) < rig.index(&a));
}

#[stilra_unit::test]
fn newly_attached_sibling_stays_above_queued_placements() {
    let mut rig = PlaceRig::new();
    let p = rig.surface();
    let a = rig.surface();
    let b = rig.surface();
    let sa = rig.subsurface(&a, &p);
    sa.place_below(&p);
    p.commit();
    let _sb = rig.subsurface(&b, &p);
    assert!(rig.sync().is_ok());
    rig.state.ready_dma();
    assert!(rig.index(&a) < rig.index(&p) && rig.index(&p) < rig.index(&b));
}

mod recreate;
