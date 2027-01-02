//! A dialog object outliving its toplevel leaves the surface's next toplevel alone.
use std::collections::BTreeMap;
use stilra_journey::testing::PassHarness;
use stilra_wlclient::noop_core;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::xdg::dialog::v1::client::{
    xdg_dialog_v1::XdgDialogV1, xdg_wm_dialog_v1::XdgWmDialogV1,
};
use wayland_protocols::xdg::shell::client::{
    xdg_surface::XdgSurface, xdg_toplevel::XdgToplevel, xdg_wm_base::XdgWmBase,
};
use wm_lifecycle::cleanup::LifecycleCleanupState as _;
use wm_state::State;
use wm_surface_model::roles::Dialog;

#[derive(Default)]
struct Probe {
    globals: BTreeMap<String, u32>,
}

stilra_journey::testing::peer::record_globals!(Probe);
noop_core!(
    Probe: WlCompositor, WlSurface, XdgWmBase, XdgSurface, XdgToplevel, XdgWmDialogV1,
    XdgDialogV1
);

#[stilra_unit::test]
fn a_stale_dialog_object_does_not_change_the_next_toplevel() {
    let (harness, stream) = PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let mut client = stilra_journey::testing::peer::Peer::<Probe>::new(stream);
    let mut pump = |client: &mut stilra_journey::testing::peer::Peer<Probe>, state: &mut State| {
        client.dispatch();
        state.dispatch_clients(&mut display).unwrap();
        display.flush_clients().unwrap();
        client.dispatch();
    };
    pump(&mut client, &mut state);

    let q = client.queue.handle();
    let compositor: WlCompositor = client.bind_default();
    let wm_base: XdgWmBase = client.bind_default();
    let manager: XdgWmDialogV1 = client.bind_default();
    let surface = compositor.create_surface(&q, ());

    let xdg = wm_base.get_xdg_surface(&surface, &q, ());
    let toplevel = xdg.get_toplevel(&q, ());
    let outlived = manager.get_xdg_dialog(&toplevel, &q, ());
    toplevel.destroy();
    xdg.destroy();
    pump(&mut client, &mut state);

    let xdg = wm_base.get_xdg_surface(&surface, &q, ());
    let toplevel = xdg.get_toplevel(&q, ());
    let current = manager.get_xdg_dialog(&toplevel, &q, ());
    current.set_modal();
    pump(&mut client, &mut state);
    assert!(state.surfaces[0].window.dialog == Dialog::Modal);

    outlived.unset_modal();
    pump(&mut client, &mut state);
    assert!(state.surfaces[0].window.dialog == Dialog::Modal);

    outlived.destroy();
    pump(&mut client, &mut state);
    assert!(state.surfaces[0].window.dialog == Dialog::Modal);

    current.destroy();
    pump(&mut client, &mut state);
    assert!(state.surfaces[0].window.dialog == Dialog::None);
}
