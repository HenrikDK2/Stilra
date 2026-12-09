use super::*;
use crate::details::LevelTarget::{Input, Output, Stream};
use stilra_pulse::cue::Cue;

#[test]
fn cue_is_chosen_per_state() {
    assert_eq!(mic_cue(true, Some(7), Input(7), true), Some(Cue::Muted));
    assert_eq!(mic_cue(true, Some(7), Input(7), false), Some(Cue::Unmuted));
}

#[test]
fn no_cue_for_other_targets_or_when_disabled() {
    assert_eq!(mic_cue(false, Some(7), Input(7), true), None);
    assert_eq!(mic_cue(true, Some(7), Input(3), true), None);
    assert_eq!(mic_cue(true, None, Input(7), true), None);
    assert_eq!(mic_cue(true, Some(7), Output, true), None);
    assert_eq!(mic_cue(true, Some(7), Stream(7), true), None);
}

fn audio(muted: bool) -> panel_media::Audio {
    let source = |index, name: &str| panel_media::Endpoint {
        index,
        name: name.into(),
        label: name.into(),
        muted,
        volume: vec![65536],
        icon: None,
    };

    panel_media::Audio {
        inputs: vec![source(7, "rode"), source(9, "usb")],
        default_input_name: Some("usb".into()),
        ..Default::default()
    }
}

#[test]
fn microphone_slider_sets_the_default_source_volume() {
    let command = microphone_command(&audio(false), Some(50));

    let wanted = volume_raw(50, VolumeRounding::Up);

    assert!(matches!(
        command,
        Some(AudioCommand::SourceVolume { index: 9, volume }) if volume == wanted
    ));
}

#[test]
fn microphone_icon_flips_the_default_source_mute() {
    assert!(matches!(
        microphone_command(&audio(false), None),
        Some(AudioCommand::SourceMute {
            index: 9,
            mute: true
        })
    ));
    assert!(matches!(
        microphone_command(&audio(true), None),
        Some(AudioCommand::SourceMute {
            index: 9,
            mute: false
        })
    ));
}

#[test]
fn without_a_default_input_the_slider_does_nothing() {
    assert!(microphone_command(&panel_media::Audio::default(), Some(10)).is_none());
}
