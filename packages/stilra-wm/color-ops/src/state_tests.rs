//! White level and output colour changes against a whole compositor state.

use crate::color_control::{set_brightness, set_reference_white};
use crate::output_color::{self, Settings, reload, start_with_target};
use crate::white_ease::WhiteEaseState as _;
use stilra_display::WhiteSource;
use wm_core_api::pixels::Pixels;

#[test]
fn pending_brightness_starts_at_visible_white_and_yields_to_an_explicit_change() {
    let mut scene = wm_testbed::Scene::new(1);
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
    output_color::start_with_target(state, settings.clone(), Pixels::Pending);

    set_brightness(state, 70);
    set_brightness(state, 30);
    let ease = state
        .render
        .color_control
        .monitor
        .eased
        .ease
        .as_ref()
        .expect("set by the calls above");
    let first = ease.start_ns;
    let halfway = first + ease.duration_ns / 2;
    state.advance_white_ease(first);
    assert_eq!(state.render.color_control.white(), Some(200));
    state.advance_white_ease(halfway);
    let eased = state
        .render
        .color_control
        .white()
        .expect("set by the calls above");
    assert_ne!(eased, 200);

    set_brightness(state, 50);
    let ease = state
        .render
        .color_control
        .monitor
        .eased
        .ease
        .as_ref()
        .expect("set by the calls above");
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
            .expect("set by the calls above")
            .description
            .luminance
            .reference_white,
        123.,
    );
}

#[test]
fn reload_at_the_same_white_reports_saved_white_without_damage() {
    let mut scene = wm_testbed::Scene::new(1);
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
    start_with_target(state, settings.clone(), Pixels::Pending);
    set_reference_white(state, 250);
    state.dirty.clear();
    assert_eq!(
        state
            .render
            .output_color
            .as_ref()
            .expect("set by the calls above")
            .white_source,
        WhiteSource::Config
    );

    settings.monitor.state.white = Some(250);
    reload(state, |_| settings.clone());
    let color = state
        .render
        .output_color
        .as_ref()
        .expect("set by the calls above");
    assert_eq!(color.description.luminance.reference_white, 250.);
    assert_eq!(color.white_source, WhiteSource::State);
    assert_eq!(state.render.color_control.white(), None);
    assert!(state.dirty.is_empty());
}
