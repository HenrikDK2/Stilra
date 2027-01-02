use crate::handlers::cleanup::LifecycleCleanupState as _;
use crate::state::State;
use crate::state::Surface;
use crate::testing::scene::Scene;
use crate::window_management::lifecycle::LifecycleState as _;
use wayland_server::Resource as _;
use wm_core::layout::Rect;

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
    scene.state.surfaces[child].window.parent_id = Some(parent_id);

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
    assert_eq!(survivor.window.parent_id, None);
}

#[stilra_unit::test]
fn child_windows_take_over_the_parent_of_a_closed_parent() {
    let mut scene = Scene::new(1);
    let ids: Vec<u32> = (4..9)
        .map(|object| {
            let index = scene.surface(0, object);
            scene.state.surfaces[index].id
        })
        .collect();
    let [root, middle, inner, child, other] = ids[..] else {
        unreachable!()
    };
    let link = |state: &mut State, id: u32, parent: u32| {
        let surface = state.surfaces.iter_mut().find(|s| s.id == id).unwrap();
        surface.window.parent_id = Some(parent);
    };
    link(&mut scene.state, middle, root);
    link(&mut scene.state, inner, middle);
    link(&mut scene.state, child, inner);

    // Both close in one pass.
    let closed = [middle, inner];
    scene
        .state
        .remove_matching_surfaces(|s| closed.contains(&s.id));
    let parent = |state: &State, id: u32| {
        let surface = state.surfaces.iter().find(|s| s.id == id).unwrap();
        surface.window.parent_id
    };
    assert_eq!(parent(&scene.state, child), Some(root));

    // X11 windows can name each other as parents.
    link(&mut scene.state, child, middle);
    link(&mut scene.state, middle, inner);
    link(&mut scene.state, inner, middle);
    scene
        .state
        .remove_matching_surfaces(|s| closed.contains(&s.id));
    assert_eq!(parent(&scene.state, child), None);

    link(&mut scene.state, other, root);
    scene.state.remove_matching_surfaces(|s| s.id == root);
    assert_eq!(parent(&scene.state, other), None);
}

#[stilra_unit::test]
fn a_burst_of_surfaces_gives_its_room_back() {
    let mut scene = Scene::new(1);
    let desktop: Vec<u32> = (4..14)
        .map(|object| {
            let index = scene.surface(0, object);
            scene.state.surfaces[index].id
        })
        .collect();

    for object in 14..150 {
        scene.surface(0, object);
    }
    let burst = scene.state.surfaces.capacity();
    assert!(burst >= 146);

    // Their objects die, as with the client of a closed window.
    let last = *desktop.last().unwrap();
    let extra: Vec<_> = scene.state.surfaces[10..]
        .iter()
        .map(|surface| surface.obj.id())
        .collect();
    for id in extra {
        let backend = scene.display.handle().backend_handle();
        backend.destroy_object::<State>(&id).unwrap();
    }
    scene.state.remove_matching_surfaces(|s| s.id > last);
    assert_eq!(scene.state.surfaces.len(), 10);
    let room = scene.state.surfaces.capacity();
    let bytes = |places: usize| places * size_of::<Surface>();
    eprintln!(
        "finding: {} -> {} bytes of surface list after a burst",
        bytes(burst),
        bytes(room)
    );
    assert!(room <= 10 + 16, "room for {room} surfaces");

    // Popups that come and go do not move the list.
    for object in 200..240 {
        let index = scene.surface(0, object);
        let popup = scene.state.surfaces[index].obj.id();
        let backend = scene.display.handle().backend_handle();
        backend.destroy_object::<State>(&popup).unwrap();
        scene.state.remove_matching_surfaces(|s| s.id > last);
        assert_eq!(scene.state.surfaces.capacity(), room);
    }
}
