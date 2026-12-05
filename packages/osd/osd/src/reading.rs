//! What the indicator popup shows.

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

impl Reading {
    /// Level bar fill, for readings that have a level.
    pub fn level(&self) -> Option<u16> {
        match self {
            Self::Volume { percent, muted } => Some(if *muted { 0 } else { *percent }),
            Self::Brightness { percent } => Some(*percent),
            _ => None,
        }
    }

    /// Text beside the icon.
    pub fn caption(&self) -> String {
        match self {
            Self::Volume { muted: true, .. } => "Muted".into(),
            Self::Volume { percent, .. } | Self::Brightness { percent } => format!("{percent}%"),
            Self::Microphone { muted: true } => "Microphone off".into(),
            Self::Microphone { muted: false } => "Microphone on".into(),
            Self::Caps { on: true } => "Caps Lock on".into(),
            Self::Caps { on: false } => "Caps Lock off".into(),
            Self::Layout(name) => name.clone(),
        }
    }
}
