//! Command line words: what `osd` is asked to show or do.

use crate::reading::Reading;
use stilra_app::timed_overlay::Request;

/// Usage text printed for unknown words.
pub const USAGE: &str = concat!(
    "usage: stilra-osd volume-up|volume-down|mute|mic-mute|brightness-up|brightness-down\n",
    "       stilra-osd caps [on|off]\n",
    "       stilra-osd layout <name>\n",
    "       stilra-osd power",
);

/// One request: an indicator to update, or the power menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    VolumeUp,
    VolumeDown,
    Mute,
    MicMute,
    BrightnessUp,
    BrightnessDown,
    /// Caps Lock state; `None` reads the keyboard LED.
    Caps(Option<bool>),
    /// Keyboard layout name to show.
    Layout(String),
    Power,
}

impl Command {
    /// Resolve device and layout policy; defer audio until its snapshot arrives.
    pub fn indicator(
        self,
        brightness: &mut crate::brightness::Brightness,
    ) -> Request<Self, Reading> {
        match self {
            Self::VolumeUp | Self::VolumeDown | Self::Mute => Request::Audio(self),
            Self::BrightnessUp | Self::BrightnessDown => brightness
                .change(&self)
                .map_or(Request::Ignore, Request::Show),
            Self::Caps(state) => Request::Show(Reading::Caps {
                on: state.unwrap_or_else(crate::reading::caps_led),
            }),
            Self::Layout(name) => Request::Show(Reading::Layout(name)),
            Self::Power | Self::MicMute => Request::Ignore,
        }
    }

    /// Parses the words after the program name.
    pub fn parse(words: &[String]) -> Result<Self, String> {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();

        match words.as_slice() {
            ["volume-up"] => Ok(Self::VolumeUp),
            ["volume-down"] => Ok(Self::VolumeDown),
            ["mute"] => Ok(Self::Mute),
            ["mic-mute"] => Ok(Self::MicMute),
            ["brightness-up"] => Ok(Self::BrightnessUp),
            ["brightness-down"] => Ok(Self::BrightnessDown),
            ["caps"] => Ok(Self::Caps(None)),
            ["caps", "on"] => Ok(Self::Caps(Some(true))),
            ["caps", "off"] => Ok(Self::Caps(Some(false))),
            ["layout", name @ ..] if !name.is_empty() => Ok(Self::Layout(name.join(" "))),
            ["power"] => Ok(Self::Power),
            _ => Err(format!("unknown command {:?}", words.join(" "))),
        }
    }
}

impl std::fmt::Display for Command {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(match self {
            Self::VolumeUp => "volume-up",
            Self::VolumeDown => "volume-down",
            Self::Mute => "mute",
            Self::MicMute => "mic-mute",
            Self::BrightnessUp => "brightness-up",
            Self::BrightnessDown => "brightness-down",
            Self::Caps(None) => "caps",
            Self::Caps(Some(true)) => "caps on",
            Self::Caps(Some(false)) => "caps off",
            Self::Layout(name) => return write!(out, "layout {name}"),
            Self::Power => "power",
        })
    }
}

impl std::str::FromStr for Command {
    type Err = String;

    fn from_str(line: &str) -> Result<Self, String> {
        let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();

        Self::parse(&words)
    }
}
