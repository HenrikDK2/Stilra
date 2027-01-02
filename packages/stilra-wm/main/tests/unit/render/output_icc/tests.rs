use wm_color_ops::color_control::set_reference_white;
use wm_color_ops::output_color::Settings;
use wm_core::pixels::Pixels;
use wm_gpu_paint::output_icc::PROFILE_LOADS;

fn settings() -> Settings {
    Settings {
        white: Some(203),
        frame_average: None,
        peak: Some(1000.),
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    }
}

#[stilra_unit::test]
fn white_steps_reuse_profile_decision() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    wm_color_ops::output_color::start_with_target(&mut state, settings(), Pixels::Pending);
    let before = PROFILE_LOADS.get();
    for nits in 210..246 {
        set_reference_white(&mut state, nits);
    }
    assert_eq!(PROFILE_LOADS.get(), before);
    assert_eq!(
        state
            .render
            .output_color
            .as_ref()
            .unwrap()
            .description
            .luminance
            .reference_white as u16,
        245
    );
}

#[stilra_unit::test]
fn unchanged_path_still_reloads_on_configuration_change() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    wm_color_ops::output_color::start_with_target(&mut state, settings(), Pixels::Pending);
    let before = PROFILE_LOADS.get();
    wm_color_ops::output_color::reload(&mut state, |_| settings());
    assert_eq!(PROFILE_LOADS.get(), before + 1);
}

#[stilra_unit::test]
fn new_target_invalidates_the_profile_and_peak() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    wm_color_ops::output_color::start_with_target(&mut state, settings(), Pixels::Pending);
    let before = PROFILE_LOADS.get();
    let mut new = settings();
    new.peak = Some(700.);
    wm_color_ops::output_color::start_with_target(&mut state, new, Pixels::Pending);
    assert_eq!(PROFILE_LOADS.get(), before + 1);
    assert_eq!(
        state.render.output_color.as_ref().unwrap().icc_peak() as u16,
        700
    );
}
