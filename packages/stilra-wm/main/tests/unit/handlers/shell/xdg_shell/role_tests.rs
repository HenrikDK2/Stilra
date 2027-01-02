use super::tests::{Probe, make_popup};
use stilra_journey::testing::PassHarness;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_protocols::xdg::shell::client::xdg_wm_base::XdgWmBase;
use wayland_server::protocol::*;
use wm_shell_proto::popup::PopupState as _;
use wm_state::State;

#[stilra_unit::test]
fn duplicate_xdg_surface_and_dual_role_are_rejected() {
    // 1) Duplicate GetXdgSurface on the same wl_surface posts a protocol error.
    let (harness, stream) = PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let mut client = stilra_journey::testing::peer::Peer::<Probe>::new(stream);
    let mut pump = |client: &mut stilra_journey::testing::peer::Peer<Probe>, state: &mut State| {
        client.dispatch();
        display.dispatch_clients(state).unwrap();
        display.flush_clients().unwrap();
        client.try_dispatch()
    };
    pump(&mut client, &mut state).unwrap();

    let q = client.queue.handle();
    let compositor: WlCompositor = client.bind_default();
    let wm_base: XdgWmBase = client.bind_default();
    let surf = compositor.create_surface(&q, ());
    let _xdg1 = wm_base.get_xdg_surface(&surf, &q, ());
    let _xdg2 = wm_base.get_xdg_surface(&surf, &q, ());
    assert!(
        pump(&mut client, &mut state).is_err(),
        "duplicate GetXdgSurface must raise a protocol error"
    );

    // 2) Parentless GetPopup followed by GetToplevel must fail instead of creating dual role.
    let (harness, stream) = PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let mut client = stilra_journey::testing::peer::Peer::<Probe>::new(stream);
    let mut pump = |client: &mut stilra_journey::testing::peer::Peer<Probe>, state: &mut State| {
        client.dispatch();
        display.dispatch_clients(state).unwrap();
        display.flush_clients().unwrap();
        client.try_dispatch()
    };
    pump(&mut client, &mut state).unwrap();

    let q = client.queue.handle();
    let compositor: WlCompositor = client.bind_default();
    let wm_base: XdgWmBase = client.bind_default();
    let surf = compositor.create_surface(&q, ());
    let xdg = wm_base.get_xdg_surface(&surf, &q, ());
    let pos = wm_base.create_positioner(&q, ());
    pos.set_size(100, 80);
    pos.set_anchor_rect(0, 0, 10, 10);
    let _popup = xdg.get_popup(None, &pos, &q, ());
    let _top = xdg.get_toplevel(&q, ());
    assert!(
        pump(&mut client, &mut state).is_err(),
        "GetToplevel after parentless GetPopup must raise AlreadyConstructed"
    );
}

#[stilra_unit::test]
fn popup_cycles_are_rejected_and_grab_walk_terminates() {
    // 1) Cyclic popup chain (A -> B -> A) is rejected with a protocol error.
    let (harness, stream) = PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let mut client = stilra_journey::testing::peer::Peer::<Probe>::new(stream);
    let mut pump = |client: &mut stilra_journey::testing::peer::Peer<Probe>, state: &mut State| {
        client.dispatch();
        display.dispatch_clients(state).unwrap();
        display.flush_clients().unwrap();
        client.try_dispatch()
    };
    pump(&mut client, &mut state).unwrap();

    let q = client.queue.handle();
    let compositor: WlCompositor = client.bind_default();
    let wm_base: XdgWmBase = client.bind_default();
    let a_surf = compositor.create_surface(&q, ());
    let a_xdg = wm_base.get_xdg_surface(&a_surf, &q, ());
    let b_surf = compositor.create_surface(&q, ());
    let b_xdg = wm_base.get_xdg_surface(&b_surf, &q, ());
    let pos = wm_base.create_positioner(&q, ());
    pos.set_size(100, 80);
    pos.set_anchor_rect(0, 0, 10, 10);
    let _a_popup = a_xdg.get_popup(Some(&b_xdg), &pos, &q, ());
    let _b_popup = b_xdg.get_popup(Some(&a_xdg), &pos, &q, ());
    assert!(
        pump(&mut client, &mut state).is_err(),
        "cyclic popup parent chain must raise a protocol error"
    );

    // 2) Even if a cyclic parent link were constructed in state, inside_popup_grab must terminate.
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
    let (_p0_surf, _p0_xdg, _p0_role) = make_popup(&wm_base, &compositor, &top_xdg, &q);
    let (_p1_surf, p1_xdg, _p1_role) = make_popup(&wm_base, &compositor, &top_xdg, &q);
    let (_p2_surf, _p2_xdg, _p2_role) = make_popup(&wm_base, &compositor, &p1_xdg, &q);
    pump(&mut client, &mut state);

    let popups: Vec<wl_surface::WlSurface> = state
        .surfaces
        .iter()
        .filter(|s| s.popups.xdg.is_some())
        .map(|s| s.obj.clone())
        .collect();
    let [p0_obj, p1_obj, p2_obj] = [popups[0].clone(), popups[1].clone(), popups[2].clone()];
    // Focus a grabbed popup p0 and force a cycle p1 <-> p2 so inside_popup_grab walks the cycle.
    state
        .surface_mut(&p0_obj)
        .unwrap()
        .popups
        .xdg
        .as_mut()
        .unwrap()
        .grabbed = true;
    state
        .surface_mut(&p1_obj)
        .unwrap()
        .popups
        .xdg
        .as_mut()
        .unwrap()
        .parent = p2_obj.clone();
    state
        .surface_mut(&p2_obj)
        .unwrap()
        .popups
        .xdg
        .as_mut()
        .unwrap()
        .parent = p1_obj.clone();
    state.focused = Some(p0_obj);
    assert!(!state.inside_popup_grab(Some(&p1_obj)));
}
