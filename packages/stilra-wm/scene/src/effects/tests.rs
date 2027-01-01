use wm_surface_model::look::Backdrop;

#[test]
fn smooth_surfaces_share_the_live_scene_but_only_windows_fade_as_a_group() {
    for mode in [Backdrop::Scene, Backdrop::Smooth, Backdrop::Window] {
        assert_eq!(mode.smooth(), mode != Backdrop::Scene);
        assert_eq!(mode.full_window(), mode == Backdrop::Window);
    }
}
