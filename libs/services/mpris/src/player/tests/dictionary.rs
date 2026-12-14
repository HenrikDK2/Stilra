use super::*;

fn malformed(mut value: Value) -> Value {
    let Value::Array(_, entries) = &mut value else {
        unreachable!()
    };
    entries.push(Value::Entry(
        Box::new(Value::String("unrelated".into())),
        Box::new(Value::Bool(false)),
    ));
    value
}

#[test]
fn malformed_dictionary_cannot_partially_update_a_player_or_application() {
    let mut player = recording();
    assert!(!player.update(
        &malformed(Value::dict_sv([
            metadata("unexpected", 10_000_000),
            ("CanControl".into(), Value::Bool(false)),
        ])),
        None,
    ));
    assert_eq!(player.title, "concert");
    assert_eq!(player.transport_buttons(), [false, true, true]);

    player.update_application(&Value::dict_sv([(
        "DesktopEntry".into(),
        Value::String("org.example.Original".into()),
    )]));
    player.update_application(&malformed(Value::dict_sv([(
        "DesktopEntry".into(),
        Value::String("org.example.Unexpected".into()),
    )])));
    assert_eq!(player.app_id(), "org.example.Original");
}

#[test]
fn malformed_nested_metadata_preserves_the_track_but_allows_other_properties() {
    let mut player = recording();
    let (key, value) = metadata("unexpected", 10_000_000);
    player.update(
        &Value::dict_sv([
            (key, malformed(value)),
            ("PlaybackStatus".into(), Value::String("Paused".into())),
        ]),
        None,
    );
    assert_eq!(player.title, "concert");
    assert_eq!(player.length_us, Some(120_000_000));
    assert_eq!(player.playback, Playback::Paused);
}

#[test]
fn duplicate_properties_use_the_last_value_at_every_dictionary_level() {
    let mut player = recording();
    player.update_application(&Value::dict_sv([
        (
            "DesktopEntry".into(),
            Value::String("org.example.First".into()),
        ),
        (
            "DesktopEntry".into(),
            Value::String("org.example.Last".into()),
        ),
    ]));
    player.update(
        &Value::dict_sv([
            metadata("first", 10_000_000),
            (
                "Metadata".into(),
                Value::dict_sv([
                    ("xesam:title".into(), Value::String("second".into())),
                    ("xesam:title".into(), Value::String("last".into())),
                ]),
            ),
            ("Position".into(), Value::I64(10)),
            ("Position".into(), Value::I64(20)),
            ("PlaybackStatus".into(), Value::String("Playing".into())),
            ("PlaybackStatus".into(), Value::String("Paused".into())),
        ]),
        None,
    );
    assert_eq!(player.app_id(), "org.example.Last");
    assert_eq!(player.title, "last");
    assert_eq!(player.current_position_us(), 20);
    assert_eq!(player.playback, Playback::Paused);
}
