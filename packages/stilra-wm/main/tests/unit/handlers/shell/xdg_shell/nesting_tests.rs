//! Popup and child window chains: how deep they may get, and that each walk visits a popup once.

use super::tests::{Probe, make_popup};
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::xdg::shell::client::xdg_popup::XdgPopup;
use wayland_protocols::xdg::shell::client::xdg_positioner::XdgPositioner;
use wayland_protocols::xdg::shell::client::xdg_surface::XdgSurface;
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use wayland_protocols::xdg::shell::client::xdg_wm_base::XdgWmBase;
use wayland_protocols::xdg::shell::server::*;
use wayland_server::{Display, Resource};
use wm::testing::PassHarness;
use wm::testing::internals::handlers::shell::xdg_shell::popup::PopupState as _;
use wm::testing::internals::user_data::Data;
use wm_shell_model::popup::Popup;
use wm_shell_model::positioner::Positioner;
use wm_state::{MAX_NESTING_DEPTH, State, SurfaceIndex};

struct Rig {
    display: Display<State>,
    state: State,
    client: wm::testing::peer::Peer<Probe>,
    compositor: WlCompositor,
    wm_base: XdgWmBase,
}

impl Rig {
    fn new() -> Self {
        let (harness, stream) = PassHarness::new(false);
        let (mut display, mut state) = harness.into_parts();
        let mut client = wm::testing::peer::Peer::<Probe>::new(stream);
        client.dispatch();
        display.dispatch_clients(&mut state).unwrap();
        display.flush_clients().unwrap();
        client.dispatch();
        let compositor = client.bind_default();
        let wm_base = client.bind_default();

        Self {
            display,
            state,
            client,
            compositor,
            wm_base,
        }
    }

    fn pump(&mut self) -> Result<(), String> {
        self.client.dispatch();
        self.display.dispatch_clients(&mut self.state).unwrap();
        self.display.flush_clients().unwrap();
        self.client.try_dispatch()
    }

    fn xdg_surface(&self) -> (WlSurface, XdgSurface) {
        let queue = self.client.queue.handle();
        let surface = self.compositor.create_surface(&queue, ());
        let xdg = self.wm_base.get_xdg_surface(&surface, &queue, ());
        (surface, xdg)
    }

    fn toplevel(&self) -> (XdgSurface, XdgToplevel) {
        let (_surface, xdg) = self.xdg_surface();
        let toplevel = xdg.get_toplevel(&self.client.queue.handle(), ());
        (xdg, toplevel)
    }

    fn popup(&self, parent: &XdgSurface) -> XdgSurface {
        let queue = self.client.queue.handle();
        make_popup(&self.wm_base, &self.compositor, parent, &queue).1
    }

    /// `count` popups, each on the one before it, the first on `parent`.
    fn popup_chain(&self, parent: &XdgSurface, count: usize) -> Vec<XdgSurface> {
        let mut chain: Vec<XdgSurface> = Vec::new();

        for _ in 0..count {
            chain.push(self.popup(chain.last().unwrap_or(parent)));
        }

        chain
    }

    fn positioner(&self) -> XdgPositioner {
        let positioner = self
            .wm_base
            .create_positioner(&self.client.queue.handle(), ());
        positioner.set_size(100, 80);
        positioner.set_anchor_rect(0, 0, 10, 10);
        positioner
    }

    fn make_popup_of(&self, child: &XdgSurface, parent: &XdgSurface) -> XdgPopup {
        let positioner = self.positioner();
        child.get_popup(Some(parent), &positioner, &self.client.queue.handle(), ())
    }

    fn parent_ids(&self) -> Vec<Option<u32>> {
        self.state
            .surfaces
            .iter()
            .map(|s| s.window.parent_id)
            .collect()
    }

    fn ids(&self) -> Vec<u32> {
        self.state.surfaces.iter().map(|s| s.id).collect()
    }
}

#[stilra_unit::test]
fn a_popup_chain_at_the_limit_is_allowed_and_one_deeper_is_a_protocol_error() {
    let mut rig = Rig::new();
    let (root, _toplevel) = rig.toplevel();
    let chain = rig.popup_chain(&root, MAX_NESTING_DEPTH);
    rig.pump().expect("a chain at the limit");

    rig.popup(&chain[MAX_NESTING_DEPTH - 1]);
    assert!(rig.pump().is_err(), "a popup beyond the limit was accepted");
}

#[stilra_unit::test]
fn joining_two_popup_chains_counts_both() {
    let mut rig = Rig::new();
    let (root, _toplevel) = rig.toplevel();
    let above = rig.popup_chain(&root, MAX_NESTING_DEPTH / 2);
    let (_surface, joint) = rig.xdg_surface();
    rig.popup_chain(&joint, MAX_NESTING_DEPTH / 2);
    rig.pump().expect("two chains within the limit");

    rig.make_popup_of(&joint, above.last().unwrap());
    assert!(rig.pump().is_err(), "the joined chain was accepted");
}

#[stilra_unit::test]
fn a_child_window_beyond_the_limit_keeps_no_parent() {
    let mut rig = Rig::new();
    let windows: Vec<_> = (0..MAX_NESTING_DEPTH + 2).map(|_| rig.toplevel()).collect();

    for pair in windows.windows(2) {
        pair[1].1.set_parent(Some(&pair[0].1));
    }

    rig.pump().expect("a deep set_parent is no protocol error");
    let ids = rig.ids();
    let parents = rig.parent_ids();
    let last = MAX_NESTING_DEPTH + 1;
    assert_eq!(parents[0], None);
    for child in 1..last {
        assert_eq!(parents[child], Some(ids[child - 1]));
    }
    assert_eq!(parents[last], None, "nested deeper than the limit");

    // Hanging the chain's root under another window counts everything below it.
    windows[0].1.set_parent(Some(&windows[last].1));
    rig.pump().unwrap();
    assert_eq!(rig.parent_ids()[0], None);
}

#[stilra_unit::test]
fn placement_visits_every_popup_once_and_after_its_parent() {
    let mut rig = Rig::new();
    let (root, _toplevel) = rig.toplevel();
    rig.popup_chain(&root, MAX_NESTING_DEPTH);
    rig.popup_chain(&root, 3);
    rig.pump().unwrap();
    // Children first, the worst order for placing front to back.
    rig.state.surfaces.reverse();

    let surfaces = &rig.state.surfaces;
    let index = SurfaceIndex::build(surfaces);
    let mut order = Vec::new();
    index.popups_after_parents(surfaces, &mut order);

    let position = |surface| order.iter().position(|&listed| listed == surface);
    assert_eq!(order.len(), MAX_NESTING_DEPTH + 3);
    for (i, surface) in surfaces.iter().enumerate() {
        assert_eq!(surface.popups.xdg.is_some(), position(i).is_some());
        let parent = index.parent(surface);
        if parent.is_some_and(|parent| surfaces[parent].popups.xdg.is_some()) {
            assert!(position(parent.unwrap()) < position(i));
        }
    }
}

/// A menu that draws part of itself in a subsurface: pressing there must not close it.
#[stilra_unit::test]
fn a_subsurface_of_the_grabbing_popup_is_inside_the_grab() {
    let (display, mut state, _connection) = crate::testing::pass::subsurface::pair();
    let menu = state.surfaces.iter().position(|s| s.sub.is_none()).unwrap();
    let part = state.surfaces.iter().position(|s| s.sub.is_some()).unwrap();
    let object = state.surfaces[menu].obj.clone();
    let placement = Positioner::default();
    let role = object
        .client()
        .unwrap()
        .create_resource::<xdg_popup::XdgPopup, _, State>(
            &display.handle(),
            1,
            Data((object.clone(), placement)),
        )
        .unwrap();
    state.surfaces[menu].popups.xdg = Some(Popup {
        role,
        parent: object.clone(),
        placement,
        grabbed: true,
        dismissed: false,
        pending_configure: false,
    });
    state.focused = Some(object);

    let part = state.surfaces[part].obj.clone();
    assert!(state.inside_popup_grab(Some(&part)));
}
