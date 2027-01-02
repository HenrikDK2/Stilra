//! Replacing an unmapped tab's subsurface does not require a round trip.
use super::*;
use wm::testing::internals::handlers::cleanup::LifecycleCleanupState as _;
use wm_window_ops::drag::DragState as _;

#[stilra_unit::test]
fn recreate_in_one_dispatch_after_switching_workspaces() {
    let mut rig = PlaceRig::new();
    let first = rig.surface();
    let second = rig.surface();
    let child = rig.surface();
    let sibling = rig.surface();
    let old = rig.subsurface(&child, &first);
    let unchanged = rig.subsurface(&sibling, &first);
    old.set_position(17, 15);
    child.damage(0, 0, 4, 5);
    child.commit();
    rig.sync().unwrap();

    let id = rig.state.surfaces[rig.index(&first)].id;
    rig.state.model.insert_with_geometry(id, None, None);
    rig.state.switch_workspace(1);
    assert_eq!(rig.state.model.active_workspace(), 1);
    let index = rig.index(&child);
    let surface = &mut rig.state.surfaces[index];
    surface.mapped = true;
    surface.image.w = 4;
    surface.image.h = 5;
    surface.hints.alpha_modifier.cached = Some(42);
    assert!(surface.rect.is_none());
    assert!(surface.sub.as_ref().unwrap().cached);

    // All three requests arrive before the display's post-dispatch cleanup.
    old.destroy();
    let new = rig.subsurface(&child, &second);
    second.commit();
    rig.sync().unwrap();
    rig.state.cleanup();
    rig.state.ready_dma();
    let surface = &rig.state.surfaces[rig.index(&child)];
    let sub = surface.sub.as_ref().unwrap();
    assert_eq!(sub.role.id().protocol_id(), new.id().protocol_id());
    assert_eq!(sub.parent.id().protocol_id(), second.id().protocol_id());
    assert_eq!(sub.offset(), (0, 0));
    assert!(sub.sync && !sub.cached);
    assert!(!surface.mapped && surface.rect.is_none());
    assert_eq!(surface.image.w, 0);
    assert_eq!(surface.hints.alpha_modifier.cached, None);
    let other = rig.state.surfaces[rig.index(&sibling)]
        .sub
        .as_ref()
        .unwrap();
    assert_eq!(other.role.id().protocol_id(), unchanged.id().protocol_id());
}

#[stilra_unit::test]
fn destroy_detaches_before_the_next_request_and_reversing_parent_is_legal() {
    let mut rig = PlaceRig::new();
    let parent = rig.surface();
    let child = rig.surface();
    let old = rig.subsurface(&child, &parent);
    rig.sync().unwrap();
    let index = rig.index(&child);
    let surface = &mut rig.state.surfaces[index];
    surface.mapped = true;
    surface.rect = Some(wm_core::layout::Rect::new(1, 2, 4, 5));
    rig.state.dirty.clear();
    old.destroy();
    let _reverse = rig.subsurface(&parent, &child);
    rig.sync().unwrap();
    let surface = &rig.state.surfaces[rig.index(&child)];
    assert!(surface.sub.is_none() && !surface.mapped && surface.rect.is_none());
    assert!(!rig.state.dirty.is_empty());
}

#[stilra_unit::test]
fn duplicate_live_subsurface_still_raises_bad_surface() {
    let mut rig = PlaceRig::new();
    let parent = rig.surface();
    let child = rig.surface();
    let _old = rig.subsurface(&child, &parent);
    let _duplicate = rig.subsurface(&child, &parent);
    let err = rig.sync().expect_err("live duplicate must be rejected");
    assert!(matches!(
        err,
        wayland_client::backend::WaylandError::Protocol(p)
            if p.code == wl_subcompositor::Error::BadSurface as u32
                && p.object_interface == "wl_subcompositor"
    ));
}

#[stilra_unit::test]
fn queued_parent_commits_survive_reusing_a_child_surface() {
    let mut rig = PlaceRig::new();
    let first = rig.surface();
    let second = rig.surface();
    let child = rig.surface();
    let sibling = rig.surface();
    let old = rig.subsurface(&child, &first);
    let unchanged = rig.subsurface(&sibling, &first);
    child.damage(0, 0, 4, 5);
    child.commit();
    unchanged.set_position(2, 3);
    sibling.damage(0, 0, 4, 5);
    sibling.commit();
    first.commit();
    rig.sync().unwrap();
    let queued = |rig: &PlaceRig, target: &wl_surface::WlSurface| {
        rig.state.surfaces[rig.index(target)].dma.queue_len()
    };
    assert_eq!(queued(&rig, &first), 1);
    assert_eq!(queued(&rig, &child), 1);

    // Reparent before draining the first tree. The new child's queue belongs
    // to the second parent and must never block or be consumed by the first.
    old.destroy();
    let new = rig.subsurface(&child, &second);
    new.set_position(6, 7);
    child.damage(0, 0, 2, 2);
    child.commit();
    second.commit();
    rig.sync().unwrap();
    assert_eq!(queued(&rig, &child), 1);
    rig.state.ready_dma();
    for target in [&first, &second, &child, &sibling] {
        assert_eq!(queued(&rig, target), 0);
    }
    for (target, offset) in [(&sibling, (2, 3)), (&child, (6, 7))] {
        let surface = &rig.state.surfaces[rig.index(target)];
        assert_eq!(surface.sub.as_ref().unwrap().offset(), offset);
    }
}
