use std::time::{Duration, Instant};
use wm::testing::internals::backend::kms::hdr_auto::{entry, outputs};
use wm_color_ops::hdr_switch::reapply_hdr;
use wm_core::config::HdrMode;
use wm_window::outputs::add_outputs;

#[stilra_unit::test]
fn holds_follow_auto_outputs_across_reorder_override_and_removal() {
    let (_display, mut state, _client) = super::cursor_state();
    add_outputs(&mut state, 1);
    state.hdr.per_output = Some(false);
    state.hdr.global = Some(HdrMode::Auto);
    let first = state.outputs[0].name.clone();
    let second = state.outputs[1].name.clone();
    let now = Instant::now();

    assert_eq!(outputs(&mut state, now), None);
    assert_eq!(state.hdr.auto.len(), 2);
    entry(&mut state.hdr.auto, &first).sync(true);
    let deadline = outputs(&mut state, now).expect("hold after content disappears");
    let now = now + Duration::from_millis(1);
    state.outputs.swap(0, 1);
    assert_eq!(outputs(&mut state, now), Some(deadline));
    state.hdr.overrides.push((second, HdrMode::Off));
    assert_eq!(outputs(&mut state, now), Some(deadline));
    assert_eq!(state.hdr.auto.len(), 1);
    assert_eq!(state.hdr.auto[0].0, first);

    state.outputs.pop();
    assert_eq!(outputs(&mut state, now), None);
    assert!(state.hdr.auto.is_empty());
}

#[stilra_unit::test]
fn an_expired_hdr_hold_restores_sdr_tuning_while_another_head_stays_hdr() {
    let (_display, mut state, _client) = super::cursor_state();
    add_outputs(&mut state, 1);
    state.hdr.per_output = Some(true);
    let left = state.outputs[0].name.clone();
    state.hdr.overrides.push((left.clone(), HdrMode::Auto));
    entry(&mut state.hdr.auto, &left).sync(true);
    let config = wm_core::config::Config::parse(
        "output {\n brightness = 60\n night-temperature = 3400\n}\n",
        wm_core::keymap::Mods::SUPER,
    )
    .unwrap();
    let settings = wm_color_ops::output_color::Settings::reloaded(&config, None, None);
    reapply_hdr(&mut state, &settings);
    assert!(state.render.sdr_output.is_none());

    let deadline = outputs(&mut state, Instant::now()).expect("content hold");
    outputs(&mut state, deadline);
    assert!(state.mixed_hdr());
    assert!(!state.outputs[0].hdr && state.outputs[1].hdr);
    let shown = state.render.sdr_output.as_ref().unwrap();
    assert_eq!(shown.config().0.brightness, 60);
    let expected = wm_kms::sdr::transform(&config.color, Some(3400.), &None);
    let mut warm = [0];
    expected.rows().argb8888(&[0xffab_cdef], &mut warm, false);
    let mut actual = [0];
    shown
        .transform
        .rows()
        .argb8888(&[0xffab_cdef], &mut actual, false);
    assert_eq!(actual, warm);
}
