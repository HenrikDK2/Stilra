//! The night light at the compositor: a neutral tint and a running fade.

use stilra_color::NEUTRAL_KELVIN;
use wm_color_ops::night_light::fade::{advance_night, set_night_kelvin};
use wm_core::config::{Config, NightLight};
use wm_core::keymap::Mods;
use wm_render::animation::advance::AnimationAdvanceState as _;
use wm_render::frame_callbacks::FrameCallbacksState as _;
use wm_view_model::night_light::Fade;

fn evening(until: &str) -> NightLight {
    let source = format!(
        "output {{\n night-temperature = 3400\n night-from = 21:00\n night-to = {until}\n latitude = 40.71\n longitude = -74\n}}\n"
    );

    Config::parse(&source, Mods::SUPER)
        .unwrap()
        .color
        .night
        .unwrap()
}

const MINUTE_NS: u64 = 60_000_000_000;

fn down() -> Fade {
    // 6500 K to 3400 K over 30 minutes: 62 steps of 25 K.
    Fade {
        from: 6500.,
        start_ns: 1_000,
        duration_ns: 30 * MINUTE_NS,
    }
}

#[stilra_unit::test]
fn night_fade_requests_no_frames() {
    let (harness, _client) = stilra_journey::testing::pass::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    state.render.night.target = 3400.;
    state.render.night.fade = Some(down());

    assert!(state.render.night.fading());
    assert!(!state.pending_callbacks());
    assert!(!state.any_animation_active());

    let now = down().start_ns + 10 * MINUTE_NS;
    advance_night(&mut state, now);
    assert_eq!(state.render.night.kelvin, down().shown(3400., now));
    assert!(!state.dirty.is_empty(), "a step damages the screen");
}

#[stilra_unit::test]
fn neutral_night_light_leaves_no_sdr_stage() {
    let (harness, _client) = stilra_journey::testing::pass::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let mut tuning = state
        .render
        .sdr_source
        .take()
        .map_or_else(Default::default, |s| s.0);
    tuning.night = Some(evening("07:00"));

    wm_color_ops::sdr_output::configure(&mut state, &tuning);
    assert!(state.render.sdr_output.is_none(), "configured but neutral");

    set_night_kelvin(&mut state, 3400.);
    assert!(
        state.render.sdr_output.is_some(),
        "night light shows a tint"
    );

    set_night_kelvin(&mut state, NEUTRAL_KELVIN);
    assert!(
        state.render.sdr_output.is_none(),
        "back to neutral drops the stage"
    );
    assert!(!state.dirty.is_empty());
}
