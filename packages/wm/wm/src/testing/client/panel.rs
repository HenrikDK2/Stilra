//! A fullscreen window covers the output and the top-layer panel stays out of sight.

use super::{Client, Handlers, delegate_noop};
use crate::testing::PassHarness;
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{self, Layer},
    zwlr_layer_surface_v1::{self, Anchor},
};
use wm_core::layout::Rect;

pub(super) type Shell = zwlr_layer_shell_v1::ZwlrLayerShellV1;
delegate_noop!(Handlers: ignore Shell);
delegate_noop!(Handlers: ignore zwlr_layer_surface_v1::ZwlrLayerSurfaceV1);

const ZONE: i32 = 60;

#[test]
fn fullscreen_covers_the_output_and_hides_the_panel_until_it_ends() {
    let (mut harness, socket) = PassHarness::new(false);
    let mut client = Client::connect(socket).unwrap();
    client.dispatch().unwrap();
    harness.dispatch_and_flush();
    client.dispatch().unwrap();
    client.create_window("app", 0);

    let queue = client.queue.handle();
    let surface = client
        .handlers
        .compositor
        .as_ref()
        .unwrap()
        .create_surface(&queue, ());
    let shell = client.handlers.layer_shell.as_ref().unwrap();
    let role = shell.get_layer_surface(&surface, None, Layer::Top, "panel".into(), &queue, ());
    role.set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left);
    role.set_size(ZONE as u32, 0);
    role.set_exclusive_zone(ZONE);
    surface.commit();
    client.dispatch().unwrap();
    harness.dispatch_and_flush();
    let (_display, mut state) = harness.into_parts();

    let mut ids = [0; 2];
    for s in &mut state.surfaces {
        s.mapped = true;
        ids[usize::from(s.layer.is_some())] = s.id;
    }
    let [window, panel] = ids;
    state.model.insert_with_geometry(window, None, None);
    state.arrange();
    let rect = |state: &crate::State, id| state.surfaces.iter().find(|s| s.id == id).unwrap().rect;

    assert!(rect(&state, panel).is_some(), "the panel shows normally");
    let tile = rect(&state, window).unwrap();
    assert!(tile.x >= ZONE, "the panel's zone is reserved from the tile");

    state.model.set_fullscreen(window, true);
    state.arrange();
    assert_eq!(
        rect(&state, window),
        Some(Rect::new(0, 0, 1920, 1080)),
        "fullscreen fills the output"
    );
    assert_eq!(rect(&state, panel), None, "the panel is hidden meanwhile");

    state.model.set_fullscreen(window, false);
    state.arrange();
    assert_eq!(rect(&state, window), Some(tile), "the tile returns");
    assert!(rect(&state, panel).is_some(), "the panel returns");
}
