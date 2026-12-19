//! Sound cue for a microphone toggle made with the `mic-mute` key command.

use std::sync::OnceLock;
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
    static CONFIGURED: OnceLock<bool> = OnceLock::new();
    *CONFIGURED
        .get_or_init(|| stilra_config::default_source().is_none_or(|source| enabled(&source)))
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
    use super::{cue_for, enabled};

    #[test]
    fn enabled_respects_last_panel_setting() {
        assert!(enabled(""));
        assert!(!enabled("panel {\n  mic-mute-sound = false\n}"));
        assert!(enabled(
            "panel {\n  mic-mute-sound = no\n  mic-mute-sound = yes\n}"
        ));
        assert!(cue_for(false, true).is_none());
        assert!(cue_for(true, true).is_some());
    }
}
