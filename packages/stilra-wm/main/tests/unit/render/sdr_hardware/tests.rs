use wm_color_ops::sdr_output::{configure, set_temperature};
use wm_core::config::ColorTuning;
use wm_gpu_paint::sdr_hardware::{Caps, Pending, applied, set_caps, take_pending};
use wm_state::State;

const CAPS: Caps = Caps {
    gamma: 1024,
    degamma: None,
    ctm: false,
};

fn state() -> State {
    let (harness, _socket) = stilra_journey::testing::PassHarness::new(false);
    harness.into_parts().1
}

fn dimmed(brightness: u8) -> ColorTuning {
    ColorTuning {
        brightness,
        ..ColorTuning::default()
    }
}

fn tuned_state() -> (State, Pending) {
    let mut state = state();
    set_caps(&mut state, Some(CAPS));
    configure(&mut state, &dimmed(60));
    let pending = take_pending(&mut state).expect("tables for the dimmed output");
    (state, pending)
}

#[stilra_unit::test]
fn accepted_tables_stop_the_tune_pass() {
    let (mut state, pending) = tuned_state();

    assert!(pending.test, "a configuration change is tested first");
    assert!(pending.tables.is_some());
    assert!(
        state.render.sdr_output.is_some(),
        "the shader runs until accepted"
    );

    applied(&mut state, &pending, Ok(()));

    assert!(state.render.sdr_output.is_none());
    assert!(state.render.sdr_hardware.active);
}

#[stilra_unit::test]
fn fade_steps_update_the_tables_without_a_test_or_the_shader() {
    let (mut state, pending) = tuned_state();
    applied(&mut state, &pending, Ok(()));

    set_temperature(&mut state, Some(3000.));
    let step = take_pending(&mut state).expect("fade step tables");

    assert!(!step.test);
    assert!(step.tables.is_some());
    assert!(state.render.sdr_output.is_none());
}

#[stilra_unit::test]
fn a_fade_step_preserves_validation_of_a_pending_configuration_change() {
    let (mut state, pending) = tuned_state();
    applied(&mut state, &pending, Ok(()));

    configure(&mut state, &dimmed(70));
    set_temperature(&mut state, Some(3400.));
    let pending = take_pending(&mut state).unwrap();
    assert!(pending.tables.is_some() && pending.test);
}

#[stilra_unit::test]
fn refused_tables_keep_the_shader_until_the_configuration_changes() {
    let (mut state, pending) = tuned_state();
    applied(&mut state, &pending, Err("refused".into()));

    assert!(state.render.sdr_output.is_some());
    assert!(!state.render.sdr_hardware.active);
    assert!(take_pending(&mut state).is_none(), "nothing to clear");

    configure(&mut state, &dimmed(60));
    assert!(
        take_pending(&mut state).is_none(),
        "the refused configuration is not retried"
    );

    configure(&mut state, &dimmed(70));
    assert!(take_pending(&mut state).is_some_and(|pending| pending.test));
}

#[stilra_unit::test]
fn a_neutral_tuning_writes_bypass_tables() {
    let (mut state, pending) = tuned_state();
    applied(&mut state, &pending, Ok(()));

    configure(&mut state, &ColorTuning::default());
    let clear = take_pending(&mut state).expect("bypass tables");

    assert!(clear.tables.is_none() && !clear.test);
    applied(&mut state, &clear, Ok(()));
    assert!(!state.render.sdr_hardware.active);
    assert!(state.render.sdr_output.is_none());
}

#[stilra_unit::test]
fn an_unchanged_reload_keeps_the_tables_without_a_test() {
    let (mut state, pending) = tuned_state();
    applied(&mut state, &pending, Ok(()));

    configure(&mut state, &dimmed(60));
    let again = take_pending(&mut state).expect("same tables");

    assert!(!again.test);
    applied(&mut state, &again, Ok(()));
    assert!(state.render.sdr_output.is_none());
}

#[stilra_unit::test]
fn a_new_session_brings_the_shader_back_until_accepted() {
    let (mut state, pending) = tuned_state();
    applied(&mut state, &pending, Ok(()));

    set_caps(&mut state, Some(CAPS));

    assert!(state.render.sdr_output.is_some());
    assert!(!state.render.sdr_hardware.active);
    assert!(take_pending(&mut state).is_some_and(|pending| pending.test));
}

#[stilra_unit::test]
fn without_caps_nothing_changes() {
    let mut state = state();
    configure(&mut state, &dimmed(60));

    assert!(take_pending(&mut state).is_none());
    assert!(state.render.sdr_output.is_some());
}

#[stilra_unit::test]
fn a_neutral_night_light_clears_the_tables_and_a_tint_brings_them_back() {
    let mut state = state();
    set_caps(&mut state, Some(CAPS));
    let source = "output {\n night-temperature = 3400\n night-from = 21:00\n night-to = 07:00\n latitude = 40.71\n longitude = -74\n}\n";
    let config = wm_core::config::Config::parse(source, wm_core::keymap::Mods::SUPER).unwrap();
    let tuning = ColorTuning {
        night: config.color.night,
        ..ColorTuning::default()
    };
    configure(&mut state, &tuning);
    let _ = take_pending(&mut state);

    set_temperature(&mut state, Some(3400.));
    let tint = take_pending(&mut state).expect("tables for the tint");
    assert!(tint.tables.is_some());
    applied(&mut state, &tint, Ok(()));
    assert!(state.render.sdr_output.is_none());
    assert!(state.render.sdr_hardware.parked());

    set_temperature(&mut state, None);
    if stilra_sys::opt!("sdr-stage-effective") {
        let clear = take_pending(&mut state).expect("bypass tables");
        assert!(clear.tables.is_none());
        applied(&mut state, &clear, Ok(()));
        assert!(!state.render.sdr_hardware.parked());
        assert!(state.render.sdr_output.is_none(), "neutral needs no shader");
    }
}
