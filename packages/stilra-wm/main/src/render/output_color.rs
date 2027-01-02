//! Lives in `wm_color_ops::output_color`; its tests need the whole compositor.
pub(crate) use wm_color_ops::output_color::{
    Monitor, OutputColor, Settings, fixture_edid, gamut_text,
};
pub(crate) use wm_color_ops::output_color::{reload, start_sdr, start_with_target, stop};

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn reload_at_the_same_white_reports_saved_white_without_damage() {
    use stilra_display::WhiteSource;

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
    start_with_target(state, settings.clone(), Pixels::Pending);
    set_reference_white(state, 250);
    state.dirty.clear();
    assert_eq!(
        state.render.output_color.as_ref().unwrap().white_source,
        WhiteSource::Config
    );

    settings.monitor.state.white = Some(250);
    reload(state, |_| settings.clone());
    let color = state.render.output_color.as_ref().unwrap();
    assert_eq!(color.description.luminance.reference_white, 250.);
    assert_eq!(color.white_source, WhiteSource::State);
    assert_eq!(state.render.color_control.white(), None);
    assert!(state.dirty.is_empty());
}
#[cfg(feature = "unit-tests")]
use crate::render::color_control::set_reference_white;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_color_ops::output_color::set_temperature;
#[cfg(feature = "unit-tests")]
use wm_core::pixels::Pixels;
