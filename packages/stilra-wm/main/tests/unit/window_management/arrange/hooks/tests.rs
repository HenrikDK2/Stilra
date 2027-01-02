//! The focus-change and capture-stop sites reach arrange through `State`'s hooks.

use std::cell::RefCell;
use std::time::Instant;

use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1;
use wayland_server::Resource;

use wm::testing::internals::user_data::Data;
use wm_links::panel_capture_hold::PanelCaptureHold as _;
use wm_state::State;

thread_local! {
    static CALLS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

fn record(call: &'static str) {
    CALLS.with_borrow_mut(|calls| calls.push(call));
}

fn full(_: &mut State) {
    record("full");
}

fn focus(_: &mut State, _: Option<u32>, _: u32) -> bool {
    record("focus");
    false
}

pub(crate) fn recorded(state: &mut State) {
    state.arranger.full = full;
    state.arranger.focus = focus;
}

pub(crate) fn calls() -> Vec<&'static str> {
    CALLS.take()
}

#[stilra_unit::test]
fn capture_stop_arranges_a_held_notification() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let handle = display.handle();
    let object = state.surfaces[0].obj.clone();
    let role = state.surfaces[0]
        .obj
        .client()
        .unwrap()
        .create_resource::<ZwlrLayerSurfaceV1, _, State>(&handle, 1, Data(object))
        .unwrap();
    state.surfaces[0].layer_shell.role = Some(role);
    state.surfaces[0].layer_shell.namespace = "notifications".into();
    state.consent.share.settings.hide_notifications = true;
    state.panel.live.started.push((7, Instant::now()));
    recorded(&mut state);

    state.panel_capture_ended(7);

    assert_eq!(calls(), ["full"]);
}
