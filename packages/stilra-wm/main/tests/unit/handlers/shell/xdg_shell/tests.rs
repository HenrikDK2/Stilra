use std::collections::BTreeMap;
use stilra_journey::testing::PassHarness;
use stilra_wlclient::noop_core;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::ext::session_lock::v1::client::ext_session_lock_manager_v1::ExtSessionLockManagerV1 as LockManager;
use wayland_protocols::ext::session_lock::v1::client::ext_session_lock_v1::ExtSessionLockV1 as Lock;
use wayland_protocols::xdg::shell::client::xdg_popup::XdgPopup;
use wayland_protocols::xdg::shell::client::xdg_positioner::XdgPositioner;
use wayland_protocols::xdg::shell::client::xdg_surface::XdgSurface;
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use wayland_protocols::xdg::shell::client::xdg_wm_base::XdgWmBase;
use wm_core::layout::Rect;
use wm_focus::place::PlaceState as _;
use wm_focus::popup_place::PopupPlaceState as _;
use wm_gpu_frame::direct::DirectState;
use wm_links::contracts::SessionLockPresentedState as _;
use wm_state::State;
use wm_window_ops::arrange::ArrangeState as _;

#[derive(Default)]
pub(super) struct Probe {
    globals: BTreeMap<String, u32>,
    popup_configures: usize,
    repositioned: Vec<u32>,
}

stilra_journey::testing::peer::record_globals!(Probe);
noop_core!(
    Probe: WlCompositor, WlSurface, XdgWmBase, XdgSurface, XdgToplevel, XdgPositioner,
    LockManager, Lock
);

impl wayland_client::Dispatch<XdgPopup, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &XdgPopup,
        event: wayland_protocols::xdg::shell::client::xdg_popup::Event,
        _: &(),
        _: &wayland_client::Connection,
        _: &wayland_client::QueueHandle<Self>,
    ) {
        use wayland_protocols::xdg::shell::client::xdg_popup::Event;

        match event {
            Event::Configure { .. } => state.popup_configures += 1,
            Event::Repositioned { token } => state.repositioned.push(token),
            _ => {}
        }
    }
}

pub(super) fn make_popup(
    wm_base: &XdgWmBase,
    compositor: &WlCompositor,
    parent: &XdgSurface,
    queue: &wayland_client::QueueHandle<Probe>,
) -> (WlSurface, XdgSurface, XdgPopup) {
    let surface = compositor.create_surface(queue, ());
    let xdg = wm_base.get_xdg_surface(&surface, queue, ());
    let pos = wm_base.create_positioner(queue, ());
    pos.set_size(100, 80);
    pos.set_anchor_rect(0, 0, 10, 10);
    let popup = xdg.get_popup(Some(parent), &pos, queue, ());
    (surface, xdg, popup)
}

fn rect_of(state: &State, id: u32) -> Option<Rect> {
    state.surfaces.iter().find(|s| s.id == id).unwrap().rect
}

#[stilra_unit::test]
fn nested_popups_in_reverse_order_clear_on_lock_and_parent_hide() {
    let (harness, stream) = PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let mut client = stilra_journey::testing::peer::Peer::<Probe>::new(stream);
    let mut pump = |client: &mut stilra_journey::testing::peer::Peer<Probe>, state: &mut State| {
        client.dispatch();
        display.dispatch_clients(state).unwrap();
        display.flush_clients().unwrap();
        client.dispatch();
    };
    pump(&mut client, &mut state);

    let q = client.queue.handle();
    let compositor: WlCompositor = client.bind_default();
    let wm_base: XdgWmBase = client.bind_default();

    let top_surf = compositor.create_surface(&q, ());
    let top_xdg = wm_base.get_xdg_surface(&top_surf, &q, ());
    let _top_role = top_xdg.get_toplevel(&q, ());
    let (_p1_surf, p1_xdg, _p1_role) = make_popup(&wm_base, &compositor, &top_xdg, &q);
    let (_p2_surf, _p2_xdg, _p2_role) = make_popup(&wm_base, &compositor, &p1_xdg, &q);
    pump(&mut client, &mut state);

    let top_id = state
        .surfaces
        .iter()
        .find(|s| s.window.toplevel.is_some())
        .unwrap()
        .id;
    let popups: Vec<u32> = state
        .surfaces
        .iter()
        .filter(|s| s.popups.xdg.is_some())
        .map(|s| s.id)
        .collect();
    let [p1_id, p2_id] = popups[..] else {
        panic!("expected 2 popups");
    };

    state.model.insert_with_geometry(top_id, None, None);
    for s in &mut state.surfaces {
        s.mapped = true;
        s.image.w = 100;
        s.image.h = 80;
    }
    // Reverse order so nested child popup (p2) is visited before parent popup (p1).
    state.surfaces.reverse();
    assert!(
        state.surfaces.iter().position(|s| s.id == p2_id).unwrap()
            < state.surfaces.iter().position(|s| s.id == p1_id).unwrap()
    );

    state.arrange();
    assert!(rect_of(&state, p1_id).is_some(), "parent popup positioned");
    assert!(rect_of(&state, p2_id).is_some(), "nested popup positioned");

    // 1) Locking clears both parent and nested child popup rects and blocks popup_rect().
    let lock = client.bind_default::<LockManager>().lock(&q, ());
    pump(&mut client, &mut state);
    assert!(state.session.lock.locked());
    assert!(rect_of(&state, p1_id).is_none(), "parent cleared on lock");
    assert!(rect_of(&state, p2_id).is_none(), "child cleared on lock");
    assert!(state.popup_rect(p2_id).is_none());

    // 2) Unlock restores both; hiding the toplevel while unlocked clears nested child
    //    in a single position_popups() call (proves fixed-point convergence).
    state.prepare_present();
    state.clock.seq += 1;
    let seq = state.clock.seq;
    state.lock_frame_shown(seq);
    pump(&mut client, &mut state);
    lock.unlock_and_destroy();
    pump(&mut client, &mut state);
    assert!(!state.session.lock.locked());
    assert!(rect_of(&state, p2_id).is_some());

    state
        .surfaces
        .iter_mut()
        .find(|s| s.id == top_id)
        .unwrap()
        .rect = None;
    state.position_popups();
    assert!(rect_of(&state, p1_id).is_none(), "parent cleared on hide");
    assert!(rect_of(&state, p2_id).is_none(), "child cleared on hide");
}

#[stilra_unit::test]
fn popup_created_while_locked_receives_configure_on_unlock() {
    let (harness, stream) = PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let mut client = stilra_journey::testing::peer::Peer::<Probe>::new(stream);
    let mut pump = |client: &mut stilra_journey::testing::peer::Peer<Probe>, state: &mut State| {
        client.dispatch();
        display.dispatch_clients(state).unwrap();
        display.flush_clients().unwrap();
        client.dispatch();
    };
    pump(&mut client, &mut state);

    let q = client.queue.handle();
    let compositor: WlCompositor = client.bind_default();
    let wm_base: XdgWmBase = client.bind_default();

    let top_surf = compositor.create_surface(&q, ());
    let top_xdg = wm_base.get_xdg_surface(&top_surf, &q, ());
    let _top_role = top_xdg.get_toplevel(&q, ());
    pump(&mut client, &mut state);

    let top_id = state
        .surfaces
        .iter()
        .find(|s| s.window.toplevel.is_some())
        .unwrap()
        .id;
    state.model.insert_with_geometry(top_id, None, None);
    state.surfaces[0].mapped = true;
    state.surfaces[0].image.w = 200;
    state.surfaces[0].image.h = 200;
    state.arrange();

    // An uncommitted popup while unlocked must not receive configure on arrange().
    let (_uncommitted_surf, _uncommitted_xdg, _uncommitted_role) =
        make_popup(&wm_base, &compositor, &top_xdg, &q);
    pump(&mut client, &mut state);
    state.arrange();
    pump(&mut client, &mut state);
    assert_eq!(
        client.probe.popup_configures, 0,
        "uncommitted popup must not receive configure before initial wl_surface.commit()"
    );

    // Lock session, then create and commit a second popup while locked.
    let lock = client.bind_default::<LockManager>().lock(&q, ());
    pump(&mut client, &mut state);
    assert!(state.session.lock.locked());

    let (p_surf, _p_xdg, _p_role) = make_popup(&wm_base, &compositor, &top_xdg, &q);
    p_surf.commit();
    pump(&mut client, &mut state);
    let popups: Vec<u32> = state
        .surfaces
        .iter()
        .filter(|s| s.popups.xdg.is_some())
        .map(|s| s.id)
        .collect();
    let [uncommitted_id, committed_id] = popups[..] else {
        panic!("expected 2 popups");
    };
    assert!(rect_of(&state, committed_id).is_none());

    // Unlock: only the committed popup receives its deferred initial configure.
    state.prepare_present();
    state.clock.seq += 1;
    let seq = state.clock.seq;
    state.lock_frame_shown(seq);
    pump(&mut client, &mut state);
    lock.unlock_and_destroy();
    pump(&mut client, &mut state);
    assert!(!state.session.lock.locked());
    assert_eq!(
        client.probe.popup_configures, 1,
        "only the committed popup must receive its configure after unlock"
    );
    assert!(
        state
            .surfaces
            .iter()
            .find(|s| s.id == uncommitted_id)
            .unwrap()
            .configures
            .sent
            .is_none(),
        "uncommitted popup must remain unconfigured across unlock"
    );
}

#[stilra_unit::test]
fn a_reposition_is_answered_while_the_parent_is_not_shown() {
    let (harness, stream) = PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let mut client = stilra_journey::testing::peer::Peer::<Probe>::new(stream);
    let mut pump = |client: &mut stilra_journey::testing::peer::Peer<Probe>, state: &mut State| {
        client.dispatch();
        display.dispatch_clients(state).unwrap();
        display.flush_clients().unwrap();
        client.dispatch();
    };
    pump(&mut client, &mut state);

    let q = client.queue.handle();
    let compositor: WlCompositor = client.bind_default();
    // Repositioning came with version 3.
    let wm_base: XdgWmBase = client.bind(3);
    let top_surf = compositor.create_surface(&q, ());
    let top_xdg = wm_base.get_xdg_surface(&top_surf, &q, ());
    let _top_role = top_xdg.get_toplevel(&q, ());
    let (_surf, _xdg, popup) = make_popup(&wm_base, &compositor, &top_xdg, &q);
    pump(&mut client, &mut state);
    assert!(state.surfaces.iter().all(|s| s.rect.is_none()));

    let pos = wm_base.create_positioner(&q, ());
    pos.set_size(50, 40);
    pos.set_anchor_rect(0, 0, 10, 10);
    popup.reposition(&pos, 7);
    pump(&mut client, &mut state);
    assert_eq!(client.probe.repositioned, [7]);
    assert_eq!(client.probe.popup_configures, 1);
}
