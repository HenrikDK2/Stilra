//! Effects glue lives in `wm-scene`; re-exported at the old paths.
#[cfg(feature = "unit-tests")]
use wm_core::layout::Rect;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_scene::effects::Backdrop;
#[cfg(feature = "unit-tests")]
pub use wm_scene::effects::Grid;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_scene::effects::animated;
pub(crate) use wm_scene::effects::{EffectsState, EffectsSurface};
pub use wm_scene::effects::{Region, Scene};

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn complete_application_windows_fade_the_live_backdrop_as_a_group() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let surface = &mut state.surfaces[0];
    surface.image.w = 100;
    surface.image.h = 80;
    let mut region = Region::default();
    region.add(Rect::new(0, 0, 100, 80));
    surface
        .material
        .blur
        .apply(&region, wm_output::scale::Scale::ONE);

    for id in ["files", "stilra-task-manager"] {
        assert_eq!(
            surface.region_backdrop(Some(id), None, false),
            Backdrop::Window
        );
        assert_eq!(
            surface.region_backdrop(Some(id), None, true),
            Backdrop::Smooth
        );
    }
    assert_eq!(
        surface.region_backdrop(Some("other"), None, false),
        Backdrop::Scene
    );
    assert_eq!(
        surface.region_backdrop(None, Some("panel"), false),
        Backdrop::Smooth
    );
    assert_eq!(
        surface.region_backdrop(None, Some("other"), true),
        Backdrop::Scene
    );

    surface.image.w += 1;
    assert_eq!(
        surface.region_backdrop(Some("files"), None, false),
        Backdrop::Scene
    );
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn smooth_surfaces_share_the_live_scene_but_only_windows_fade_as_a_group() {
    for mode in [Backdrop::Scene, Backdrop::Smooth, Backdrop::Window] {
        assert_eq!(mode.smooth(), mode != Backdrop::Scene);
        assert_eq!(mode.full_window(), mode == Backdrop::Window);
    }
}
