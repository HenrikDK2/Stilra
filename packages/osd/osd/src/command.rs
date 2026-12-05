//! Command line words: what `osd` is asked to show or do.

/// Usage text printed for unknown words.
pub const USAGE: &str = concat!(
    "usage: osd volume-up|volume-down|mute|mic-mute|brightness-up|brightness-down\n",
    "       osd caps [on|off]\n",
    "       osd layout <name>\n",
    "       osd power",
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

    /// The line a client sends to the running indicator.
    pub fn line(&self) -> String {
        match self {
            Self::VolumeUp => "volume-up".into(),
            Self::VolumeDown => "volume-down".into(),
            Self::Mute => "mute".into(),
            Self::MicMute => "mic-mute".into(),
            Self::BrightnessUp => "brightness-up".into(),
            Self::BrightnessDown => "brightness-down".into(),
            Self::Caps(None) => "caps".into(),
            Self::Caps(Some(true)) => "caps on".into(),
            Self::Caps(Some(false)) => "caps off".into(),
            Self::Layout(name) => format!("layout {name}"),
            Self::Power => "power".into(),
        }
    }

    /// Parses a line produced by [`Command::line`].
    pub fn from_line(line: &str) -> Result<Self, String> {
        let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();

        Self::parse(&words)
    }
}
