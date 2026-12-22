use crate::{
    Capabilities, EdidIdentity, Field, MonitorId, MonitorState, Source, WhiteInputs, WhiteSource,
};

fn field<T>(value: T) -> Field<T> {
    Field {
        value,
        source: Source::Edid,
    }
}

fn caps(serial: u32) -> Capabilities {
    Capabilities {
        manufacturer: Some(field("SAM".to_owned())),
        product: Some(field(0x7101)),
        serial: Some(field(serial)),
        ..Capabilities::default()
    }
}

#[test]
fn identity_uses_serial_and_falls_back_to_connector() {
    assert_eq!(
        MonitorId::new(Some(&EdidIdentity::of(&caps(42))), "DP-1").as_str(),
        "SAM-7101-42"
    );
    assert_eq!(
        MonitorId::new(Some(&EdidIdentity::of(&caps(0))), "DP-2").as_str(),
        "SAM-7101-DP-2"
    );
    assert_eq!(MonitorId::new(None, "../x").as_str(), "unknown-.._x");
    assert!(!MonitorId::new(None, "a/b").as_str().contains('/'));
}

#[test]
fn a_description_names_make_model_and_serial_in_words_the_config_can_hold() {
    let mut monitor = caps(42);
    assert_eq!(monitor.description(), "SAM 7101 42");
    monitor.name = Some(field(" Wide  {27\" = #1} ".to_owned()));
    monitor.serial_text = Some(field("H4\u{0}ZR".to_owned()));
    assert_eq!(monitor.description(), "SAM Wide 27 1 H4 ZR");
    monitor.name = Some(field(" ".to_owned()));
    monitor.serial_text = None;
    monitor.serial = Some(field(0));
    assert_eq!(monitor.description(), "SAM 7101");
    assert_eq!(Capabilities::default().description(), "");
}

#[test]
fn state_round_trips_and_rejects_corruption() {
    let state = MonitorState {
        white: Some(250),
        brightness: Some(80),
        gamut: Some("srgb".into()),
        metadata: Some("none".into()),
        notes: vec!["black floor 0.12".into()],
    };

    assert_eq!(MonitorState::parse(&state.render()), Ok(state));
    assert_eq!(MonitorState::parse(""), Ok(MonitorState::default()));

    for bad in [
        "white = abc",
        "white = 0",
        "brightness = 101",
        "gamut = wide",
        "mystery = 1",
        "garbage",
        "\u{0}\u{1}",
        &"note = x\n".repeat(1000),
    ] {
        assert!(MonitorState::parse(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn white_precedence_is_config_state_edid_default() {
    let all = WhiteInputs {
        configured: Some(100.),
        state: Some(200.),
        frame_average: Some(1000.),
    };

    let edid = |average| WhiteInputs {
        frame_average: Some(average),
        ..WhiteInputs::default()
    };

    let cases = [
        (all, 100., WhiteSource::Config),
        (
            WhiteInputs {
                configured: None,
                ..all
            },
            200.,
            WhiteSource::State,
        ),
        (
            WhiteInputs {
                configured: None,
                state: None,
                ..all
            },
            500.,
            WhiteSource::Edid,
        ),
        (edid(150.), 200., WhiteSource::Edid),
        (edid(283.), 283., WhiteSource::Edid),
        (edid(500.), 500., WhiteSource::Edid),
        (edid(1000.), 500., WhiteSource::Edid),
        (WhiteInputs::default(), 200., WhiteSource::Default),
        (
            WhiteInputs {
                state: Some(f64::NAN),
                ..WhiteInputs::default()
            },
            200.,
            WhiteSource::Default,
        ),
    ];

    for (inputs, nits, source) in cases {
        assert_eq!(crate::resolve_white(&inputs), (nits, source), "{inputs:?}");
    }
}

#[test]
fn blank_descriptor_keeps_identical_panels_distinct() {
    let mut identity = EdidIdentity::of(&caps(0));
    for blank in ["", "   ", "\t"] {
        identity.serial_text = Some(blank.into());
        for connector in ["DP-1", "DP-2"] {
            assert_eq!(
                MonitorId::new(Some(&identity), connector).as_str(),
                format!("SAM-7101-{connector}")
            );
        }
    }
    identity.serial_text = Some("AB123".into());
    assert_eq!(
        MonitorId::new(Some(&identity), "DP-2").as_str(),
        "SAM-7101-AB123"
    );
}
