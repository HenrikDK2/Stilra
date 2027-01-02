//! A synchronized child retains cached attachments until its parent applies them.
use super::*;
use wm::testing::internals::commit::subsurfaces::SubsurfacesStateOps as _;
use wm_state::ImportsDestroy;

#[stilra_unit::test]
fn destroyed_subsurface_cached_attachment_survives_until_superseded() {
    let (display, mut state, _connection) = crate::testing::pass::subsurface::pair();
    let buffer = buffer(&display, &state, 1);
    let mut imports = Imports::default();
    imports.buffers.insert(buffer.clone(), (None, None));
    let object = state.surfaces[1].obj.clone();
    state.surfaces[1].staged.buffer = Update::Set(buffer.clone());
    state.commit(&object);
    assert!(state.surfaces[1].staged.buffer.is_preserved());
    assert!(state.surfaces[1].sub.as_ref().unwrap().caches(&buffer));

    destroy(&display, &mut imports, &buffer);
    imports.reap_destroyed(&state.surfaces);
    imports.purge(&state, 0);
    assert_eq!(imports.buffers.len(), 1);
    state.surfaces[1].staged.buffer = Update::Clear;
    state.commit(&object);
    imports.reap_destroyed(&state.surfaces);
    assert!(imports.buffers.is_empty());
    assert!(imports.retention.destroyed.is_empty());
}
