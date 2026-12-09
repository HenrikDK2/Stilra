use super::mic_cue;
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
