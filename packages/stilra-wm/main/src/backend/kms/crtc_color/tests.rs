use super::*;

#[stilra_unit::test]
fn refusal_bypasses_the_previously_active_tables_before_using_software() {
    use crate::render::sdr_output;
    use wm_core::config::ColorTuning;

    let (harness, _socket) = crate::testing::PassHarness::new(false);
    let mut state = harness.into_parts().1;
    sdr_hardware::set_caps(
        &mut state,
        Some(Caps {
            gamma: 1024,
            degamma: None,
            ctm: false,
        }),
    );
    let tune = |state: &mut State, brightness| {
        sdr_output::configure(
            state,
            &ColorTuning {
                brightness,
                ..Default::default()
            },
        );
        sdr_hardware::take_pending(state).unwrap()
    };
    let original = tune(&mut state, 60);
    sdr_hardware::applied(&mut state, &original, Ok(()));
    let updated = tune(&mut state, 75);
    let mut calls = Vec::new();
    let staged = apply_for_frame(&mut state, updated, true, |pending| {
        calls.push(pending.tables.is_some());
        if pending.tables.is_some() {
            Err(StageError::Refused("TEST_ONLY refused".into()))
        } else {
            Ok(())
        }
    })
    .unwrap()
    .unwrap();

    assert_eq!(calls, [true, false]);
    assert!(staged.tables.is_none());
    assert!(!state.render.sdr_hardware.active());
    assert!(state.render.sdr_output.is_some());
}

#[stilra_unit::test]
fn a_failed_bypass_defers_the_update_until_a_frame_can_use_one_conversion() {
    use crate::render::sdr_output;
    use wm_core::config::ColorTuning;

    let (harness, _socket) = crate::testing::PassHarness::new(false);
    let mut state = harness.into_parts().1;
    sdr_hardware::set_caps(
        &mut state,
        Some(Caps {
            gamma: 1024,
            degamma: None,
            ctm: false,
        }),
    );
    sdr_output::configure(
        &mut state,
        &ColorTuning {
            brightness: 60,
            ..Default::default()
        },
    );
    let original = sdr_hardware::take_pending(&mut state).unwrap();
    sdr_hardware::applied(&mut state, &original, Ok(()));
    sdr_output::configure(
        &mut state,
        &ColorTuning {
            brightness: 75,
            ..Default::default()
        },
    );

    let update = sdr_hardware::take_pending(&mut state).unwrap();
    let transient = apply_for_frame(&mut state, update, true, |_| {
        Err(StageError::Retry("blob temporarily unavailable".into()))
    });
    assert!(matches!(transient, Err(reason) if reason == "blob temporarily unavailable"));
    let update = sdr_hardware::take_pending(&mut state).unwrap();
    assert!(update.test && update.tables.is_some());
    let set = |pending: &Pending, bypass_ok| {
        if pending.tables.is_some() {
            Err(StageError::Refused("TEST_ONLY refused".into()))
        } else if bypass_ok {
            Ok(())
        } else {
            Err(StageError::Retry("bypass not staged".into()))
        }
    };
    let failed = apply_for_frame(&mut state, update, true, |pending| set(pending, false));
    assert!(matches!(failed, Err(reason) if reason == "bypass not staged"));
    assert!(state.render.sdr_hardware.active());

    let update = sdr_hardware::take_pending(&mut state).unwrap();
    assert!(
        update.test && update.tables.is_some(),
        "keep the requested update across failure"
    );
    let bypass = apply_for_frame(&mut state, update, true, |pending| set(pending, true))
        .unwrap()
        .unwrap();
    assert!(bypass.tables.is_none());
    assert!(!state.render.sdr_hardware.active());
    assert!(state.render.sdr_output.is_some());
}
