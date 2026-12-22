use super::*;
use crate::testing::scene::Scene;

#[stilra_unit::test]
fn unmap_surface_clears_floating_rect_and_marks_dirty() {
    let mut scene = Scene::new(1);
    let idx = scene.surface(0, 4);
    let rect = Rect::new(10, 20, 100, 80);
    scene.state.surfaces[idx].mapped = true;
    scene.state.surfaces[idx].x.floating = true;
    scene.state.surfaces[idx].rect = Some(rect);
    scene.state.dirty.clear();

    assert!(scene.state.unmap_surface(idx));
    assert!(scene.state.surfaces[idx].rect.is_none());
    assert!(!scene.state.dirty.is_empty());
}

#[stilra_unit::test]
fn cleanup_clears_dangling_parent_id_when_parent_surface_dies() {
    let mut scene = Scene::new(2);
    let parent = scene.surface(0, 4);
    let child = scene.surface(1, 4);
    let parent_id = scene.state.surfaces[parent].id;
    let child_id = scene.state.surfaces[child].id;
    scene.state.surfaces[child].parent_id = Some(parent_id);

    scene.display.handle().backend_handle().kill_client(
        scene.clients[0].0.id(),
        wayland_server::backend::DisconnectReason::ConnectionClosed,
    );
    scene.display.dispatch_clients(&mut scene.state).unwrap();
    scene.state.cleanup();

    let survivor = scene
        .state
        .surfaces
        .iter()
        .find(|s| s.id == child_id)
        .unwrap();
    assert_eq!(survivor.parent_id, None);
}
