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

/// Failure while parsing `stilra-osd` command words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandError {
    ControlCharactersInLayout,
    Unknown(String),
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ControlCharactersInLayout => {
                out.write_str("layout name cannot contain control characters")
            }
            Self::Unknown(command) => write!(out, "unknown command {command:?}"),
        }
    }
}

impl std::error::Error for CommandError {}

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
    pub fn parse(words: &[String]) -> Result<Self, CommandError> {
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
            ["layout", name @ ..] if !name.is_empty() => {
                let joined = name.join(" ");
                if joined.chars().any(char::is_control) {
                    return Err(CommandError::ControlCharactersInLayout);
                }
                Ok(Self::Layout(joined))
            }
            ["power"] => Ok(Self::Power),
            _ => Err(CommandError::Unknown(words.join(" "))),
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
    type Err = CommandError;

    fn from_str(line: &str) -> Result<Self, CommandError> {
        let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();

        Self::parse(&words)
    }
}

#[cfg(test)]
mod tests {
    use super::Command;

    #[test]
    fn layout_rejects_newline_and_control_injection() {
        for bad in ["us\npower", "us\rpower", "us\0power"] {
            let args = vec!["layout".to_owned(), bad.to_owned()];
            assert!(Command::parse(&args).is_err(), "{bad:?}");
        }
        let ok = vec!["layout".to_owned(), "English".to_owned(), "(US)".to_owned()];
        assert_eq!(
            Command::parse(&ok),
            Ok(Command::Layout("English (US)".into()))
        );
    }
}
