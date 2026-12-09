//! Sound cue for a microphone toggle made with the `mic-mute` key command.

use stilra_app::pulse::cue::{self, Cue, Environment};

/// Setting in the `panel` block shared with the panel's own microphone toggles.
const SETTING: &str = "mic-mute-sound";

/// Whether `source` enables the cue: on unless the last setting says `no` or `false`.
pub fn enabled(source: &str) -> bool {
    !stilra_config::block_settings(source, "panel")
        .filter(|(key, _)| *key == SETTING)
        .last()
        .is_some_and(|(_, value)| matches!(value, "no" | "false"))
}

/// The cue for a confirmed toggle. Only user toggles reach this: the key command is the
/// sole caller, so startup and device hotplug never play one.
pub fn cue_for(enabled: bool, muted: bool) -> Option<Cue> {
    enabled.then(|| Cue::microphone(muted))
}

fn configured() -> bool {
    stilra_config::default_path()
        .and_then(|path| stilra_config::read_to_string(&path).ok())
        .is_none_or(|source| enabled(&source))
}

/// Plays the cue for the state the server confirmed; never blocks.
pub fn play(muted: bool) {
    if let Some(cue) = cue_for(configured(), muted)
        && let Err(error) = cue::play(cue, &Environment::current())
    {
        stilra_log::warn!("app", "osd: microphone cue: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_defaults_on_and_follows_the_panel_block() {
        assert!(enabled(""));
        assert!(enabled("panel {\n mic-mute-sound = yes\n}\n"));
        assert!(!enabled("panel {\n mic-mute-sound = no\n}\n"));
        assert!(!enabled("panel {\n mic-mute-sound = false\n}\n"));
        assert!(enabled("other {\n mic-mute-sound = no\n}\n"));
        assert!(enabled(
            "panel {\n mic-mute-sound = no\n mic-mute-sound = yes\n}\n"
        ));
    }

    #[test]
    fn cue_is_chosen_per_state_and_respects_the_setting() {
        assert_eq!(cue_for(true, true), Some(Cue::Muted));
        assert_eq!(cue_for(true, false), Some(Cue::Unmuted));
        assert_eq!(cue_for(false, true), None);
        assert_eq!(cue_for(false, false), None);
    }
}
