//! Lives in `wm_color_ops::white_ease`; its tests need the whole compositor.
pub(crate) use wm_color_ops::white_ease::WhiteEaseState;

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn pending_brightness_starts_at_visible_white_and_yields_to_an_explicit_change() {
    use super::output_color::{
        Settings, {self},
    };

    let mut scene = crate::testing::scene::Scene::new(1);
    let state = &mut scene.state;
    let mut settings = Settings {
        white: None,
        frame_average: None,
        peak: None,
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    };
    output_color::start_with_target(state, settings.clone(), wm_core::pixels::Pixels::Pending);

    set_brightness(state, 70);
    set_brightness(state, 30);
    let ease = state
        .render
        .color_control
        .monitor
        .eased
        .ease
        .as_ref()
        .unwrap();
    let first = ease.start_ns;
    let halfway = first + ease.duration_ns / 2;
    state.advance_white_ease(first);
    assert_eq!(state.render.color_control.white(), Some(200));
    state.advance_white_ease(halfway);
    let eased = state.render.color_control.white().unwrap();
    assert_ne!(eased, 200);

    set_brightness(state, 50);
    let ease = state
        .render
        .color_control
        .monitor
        .eased
        .ease
        .as_ref()
        .unwrap();
    assert_eq!(ease.from, f64::from(eased));
    let end = ease.start_ns + ease.duration_ns;
    set_reference_white(state, 222);
    state.advance_white_ease(end);
    assert_eq!(state.render.color_control.white(), Some(222));
    assert_eq!(state.take_max_fall_signal(), None);

    set_brightness(state, 60);
    settings.white = Some(123);
    output_color::reload(state, |_| settings.clone());
    assert!(!state.white_ease_active());
    assert_eq!(state.render.color_control.white(), None);
    assert_eq!(
        state
            .render
            .output_color
            .as_ref()
            .unwrap()
            .description
            .luminance
            .reference_white,
        123.,
    );
}
#[cfg(feature = "unit-tests")]
use crate::render::color_control::{set_brightness, set_reference_white};
