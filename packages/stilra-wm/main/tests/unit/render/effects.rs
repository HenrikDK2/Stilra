use wm_core::layout::Rect;
use wm_scene::effects::Region;

pub(crate) use wm_scene::effects::Backdrop;

#[stilra_unit::test]
fn complete_application_windows_fade_the_live_backdrop_as_a_group() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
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

pub(crate) use wm_scene::effects::EffectsSurface;
