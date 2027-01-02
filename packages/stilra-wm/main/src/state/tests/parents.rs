use crate::state::SurfaceIndex;

#[stilra_unit::test]
fn a_subsurface_resolves_to_its_parent_as_root() {
    let (_display, state, _connection) = crate::testing::pass::subsurface::pair();
    let surfaces = &state.surfaces;
    let child = surfaces.iter().position(|s| s.sub.is_some()).unwrap();
    let parent = surfaces.iter().position(|s| s.sub.is_none()).unwrap();
    let index = SurfaceIndex::build(surfaces);

    assert_eq!(index.parent(&surfaces[child]), Some(parent));
    assert_eq!(index.parent(&surfaces[parent]), None);
    assert_eq!(index.root(surfaces, child), parent);
    assert_eq!(index.root(surfaces, parent), parent);
    assert_eq!(index.tracked_root(surfaces, child), Some(parent));
    assert_eq!(index.tracked_root(surfaces, parent), Some(parent));
}

#[stilra_unit::test]
fn an_orphaned_subsurface_is_its_own_root_but_has_no_tracked_root() {
    let (_display, state, _connection) = crate::testing::pass::subsurface::pair();
    let child = state.surfaces.iter().position(|s| s.sub.is_some()).unwrap();
    let orphan = &state.surfaces[child..=child];
    let index = SurfaceIndex::build(orphan);

    assert_eq!(index.parent(&orphan[0]), None);
    assert_eq!(index.root(orphan, 0), 0);
    assert_eq!(index.tracked_root(orphan, 0), None);
}
