use wm_state::{IdIndex, IdLookups};

#[stilra_unit::test]
fn lookups_agree_with_a_front_to_back_scan() {
    let (_display, state, _connection) = crate::testing::pass::subsurface::pair();
    let surfaces = &state.surfaces;
    let index = IdIndex::build(surfaces);
    let mut lookups = IdLookups::default();

    for _ in 0..2 {
        for (i, surface) in surfaces.iter().enumerate() {
            let first = surfaces.iter().position(|s| s.id == surface.id);

            assert_eq!(index.get(surface.id), first, "surface {i}");
            assert_eq!(lookups.find(surfaces, surface.id), first, "surface {i}");
        }
    }

    assert_eq!(index.get(u32::MAX), None);
    assert_eq!(lookups.find(surfaces, u32::MAX), None);
}
