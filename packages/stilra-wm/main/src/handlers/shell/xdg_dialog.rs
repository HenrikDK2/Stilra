//! Lives in `wm_shell_proto::xdg_dialog`.

#[cfg(feature = "unit-tests")]
use crate::state::State;
pub(crate) use wm_shell_proto::xdg_dialog::*;
#[cfg(feature = "unit-tests")]
use wm_surface_model::roles::Dialog;

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn cyclic_parent_id_is_detected_and_modal_child_terminates() {
    let mut scene = crate::testing::scene::Scene::new(1);
    let a = scene.surface(0, 4);
    let b = scene.surface(0, 4);
    let id_a = scene.state.surfaces[a].id;
    let id_b = scene.state.surfaces[b].id;

    assert!(!scene.state.parent_allowed(id_a, id_a));
    scene.state.surfaces[b].window.parent_id = Some(id_a);
    assert!(!scene.state.parent_allowed(id_a, id_b));
    assert!(scene.state.parent_allowed(id_b, id_a));

    // Even if a cycle is injected directly, modal_child never returns self.
    scene.state.surfaces[a].window.parent_id = Some(id_b);
    scene.state.surfaces[a].window.dialog = Dialog::Modal;
    scene.state.surfaces[b].window.dialog = Dialog::Modal;
    scene.state.surfaces[a].rect = Some(wm_core::layout::Rect::new(0, 0, 10, 10));
    scene.state.surfaces[b].rect = Some(wm_core::layout::Rect::new(0, 0, 10, 10));
    assert_eq!(scene.state.modal_child(id_a), Some(id_b));
}

#[cfg(feature = "unit-tests")]
mod tests;
