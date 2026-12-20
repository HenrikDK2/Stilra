use super::PassHarness;
use crate::testing::Client;
use wm_core::layout::Rect;

impl PassHarness {
    pub(crate) fn focus_pair() -> (Self, Client) {
        let (mut harness, socket) = PassHarness::new(false);
        let mut client = Client::connect(socket).unwrap();
        client.dispatch().unwrap();
        harness.dispatch_and_flush();
        client.dispatch().unwrap();
        client.create_window("left", 0x123456);
        client.create_window("right", 0x654321);
        client.dispatch().unwrap();
        harness.dispatch_and_flush();
        harness.map_toplevels(2);
        (harness, client)
    }
}

#[stilra_unit::test]
fn activating_visible_tiles_damages_marks_but_raising_floats_repaints_content() {
    let (harness, _client) = PassHarness::focus_pair();
    let [first, second] = [harness.surface_id(0), harness.surface_id(1)];
    let (_display, mut state) = harness.into_parts();
    state.model.focus(second);
    state.arrange();
    state.dirty.clear();

    state.focus_by_pointer();
    state.activate_toplevel(first);
    assert_eq!(state.model.current(), Some(first));
    assert!(!state.dirty.is_empty());
    let tile = state.model.rect(first).unwrap();
    let inside = tile.inset_by(16);
    assert!(state.dirty.iter().all(|rect| rect.clip(inside).is_empty()));

    state.model.set_fullscreen(first, true);
    state.arrange();
    state.dirty.clear();
    state.activate_toplevel(second);
    let shown = state.model.rect(second).unwrap();
    assert!(state.dirty.iter().any(|rect| rect.clip(shown) == shown));
    state.model.set_fullscreen(first, false);

    let overlap = Rect::new(120, 120, 512, 320);
    for id in [first, second] {
        assert!(state.model.set_float(id, true, overlap));
    }
    state.arrange();
    state.dirty.clear();
    state.activate_toplevel(first);
    assert_eq!(state.model.current(), Some(first));
    let raised = state.model.rect(first).unwrap();
    assert!(state.dirty.iter().any(|rect| rect.clip(raised) == raised));
}
