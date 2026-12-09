//! What the indicator popup shows.

use stilra_ui::IconKind;

/// One indicator state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reading {
    /// Output volume in percent (0 to 100) and whether the sink is muted.
    Volume {
        percent: u16,
        muted: bool,
    },
    Microphone {
        muted: bool,
    },
    /// Backlight level in percent.
    Brightness {
        percent: u16,
    },
    Caps {
        on: bool,
    },
    Layout(String),
}

impl stilra_app::timed_overlay::Card for Reading {
    fn warning(&self) -> bool {
        matches!(self, Self::Microphone { muted: true })
    }

    fn icon(&self) -> Option<IconKind> {
        let icon = match self {
            Self::Volume { muted: true, .. } => IconKind::VolumeMute,
            Self::Volume { percent, .. } if *percent < 34 => IconKind::VolumeLow,
            Self::Volume { .. } => IconKind::VolumeHigh,
            Self::Microphone { muted: true } => IconKind::MicrophoneOff,
            Self::Microphone { muted: false } => IconKind::Microphone,
            Self::Brightness { .. } => IconKind::Brightness,
            Self::Caps { .. } => IconKind::Lock,
            Self::Layout(_) => return None,
        };

        Some(icon)
    }

    /// Level bar fill, for readings that have a level.
    fn level(&self) -> Option<u16> {
        match self {
            Self::Volume { percent, muted } => Some(if *muted { 0 } else { *percent }),
            Self::Brightness { percent } => Some(*percent),
            _ => None,
        }
    }

    /// Text beside the icon.
    fn caption(&self) -> String {
        match self {
            Self::Volume { muted: true, .. } => "Muted".into(),
            Self::Volume { percent, .. } | Self::Brightness { percent } => format!("{percent}%"),
            Self::Microphone { muted: true } => "Microphone muted".into(),
            Self::Microphone { muted: false } => "Microphone on".into(),
            Self::Caps { on: true } => "Caps Lock on".into(),
            Self::Caps { on: false } => "Caps Lock off".into(),
            Self::Layout(name) => name.clone(),
        }
    }
}

/// Caps Lock LED directories, replaceable for tests.
const LED_ROOT_VARIABLE: &str = "OSD_LED_ROOT";
const DEFAULT_LED_ROOT: &str = "/sys/class/leds";

/// Caps Lock state from the keyboard LED, off when none exists.
pub fn caps_led() -> bool {
    let root = std::env::var(LED_ROOT_VARIABLE).unwrap_or_else(|_| DEFAULT_LED_ROOT.into());
    let Ok(entries) = std::fs::read_dir(root) else {
        return false;
    };

    entries.flatten().any(|entry| {
        let named = entry.file_name().to_string_lossy().ends_with("::capslock");
        let lit = std::fs::read_to_string(entry.path().join("brightness"));

        named && lit.is_ok_and(|value| value.trim() != "0")
    })
}

#[cfg(test)]
mod tests {
    use super::Reading;
    use stilra_app::timed_overlay::Card;

    #[test]
    fn microphone_card_is_labelled_and_red_only_when_muted() {
        let (muted, live) = (
            Reading::Microphone { muted: true },
            Reading::Microphone { muted: false },
        );

        assert_eq!(muted.caption(), "Microphone muted");
        assert_eq!(live.caption(), "Microphone on");
        assert!(muted.warning() && !live.warning());
        assert_ne!(muted.icon(), live.icon());
    }
}
