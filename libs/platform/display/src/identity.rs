//! Monitor identity and the per-monitor state that outlives a session.
//!
//! The identity is the EDID manufacturer, product code and serial; a monitor without a
//! serial also carries its connector name so two identical panels stay apart. The state is
//! a small `key = value` text; a file that does not parse as a whole is ignored.
use crate::Capabilities;

/// Longest state file read; a larger one is corrupt by definition.
pub const MAX_STATE_BYTES: usize = 4096;
/// Longest single note kept.
const MAX_NOTE: usize = 200;
/// Most notes kept; the oldest are dropped.
const MAX_NOTES: usize = 16;

/// The EDID fields a monitor is told apart by.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EdidIdentity {
    pub manufacturer: Option<String>,
    pub product: Option<u16>,
    pub serial: Option<u32>,
    pub serial_text: Option<String>,
}

impl EdidIdentity {
    pub fn of(caps: &Capabilities) -> Self {
        Self {
            manufacturer: caps.manufacturer.as_ref().map(|f| f.value.clone()),
            product: caps.product.as_ref().map(|f| f.value),
            serial: caps.serial.as_ref().map(|f| f.value),
            serial_text: caps.serial_text.as_ref().map(|f| f.value.clone()),
        }
    }
}

impl Capabilities {
    /// Make, model and serial as the config names the monitor: `output "ACM Wide 27 42" { }`.
    /// Parts the EDID leaves out are missing here too. Characters the config cannot hold
    /// in a block header count as spaces.
    pub fn description(&self) -> String {
        let make = self.manufacturer.as_ref().map(|f| f.value.clone());
        let name = self.name.as_ref().map(|f| f.value.clone());
        let product = || self.product.as_ref().map(|f| format!("{:04x}", f.value));
        let text = self.serial_text.as_ref().map(|f| f.value.clone());
        let number = || {
            let serial = self.serial.as_ref().filter(|f| f.value != 0)?;
            Some(serial.value.to_string())
        };
        let known = |part: &String| !part.trim().is_empty();
        let parts = [
            make,
            name.filter(known).or_else(product),
            text.filter(known).or_else(number),
        ];

        parts
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
            .split(|c: char| c.is_whitespace() || c.is_control() || "\"{}=#".contains(c))
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Stable name of one monitor, usable as a file name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorId(String);

impl MonitorId {
    /// Identity of the monitor on `connector` with EDID fields `edid`.
    pub fn new(edid: Option<&EdidIdentity>, connector: &str) -> Self {
        let Some(edid) = edid else {
            return Self(clean(&format!("unknown-{connector}")));
        };

        let manufacturer = edid.manufacturer.as_deref().unwrap_or("unknown");
        let product = edid.product.unwrap_or(0);
        let serial = edid
            .serial
            .map(|serial| serial.to_string())
            .filter(|serial| serial != "0")
            .or_else(|| {
                edid.serial_text
                    .clone()
                    .filter(|text| !text.trim().is_empty())
            });

        Self(clean(&match serial {
            Some(serial) => format!("{manufacturer}-{product:04x}-{serial}"),
            None => format!("{manufacturer}-{product:04x}-{connector}"),
        }))
    }

    /// File-name safe text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Keep `[A-Za-z0-9._-]`, replace the rest, and never start with a dot.
fn clean(text: &str) -> String {
    let text: String = text
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();

    format!("{}{}", if text.starts_with('.') { "_" } else { "" }, text)
}

/// What is remembered about one monitor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MonitorState {
    /// SDR white in nits (set by the brightness keys).
    pub white: Option<u16>,
    /// Brightness percentage.
    pub brightness: Option<u8>,
    /// `native` or `srgb`.
    pub gamut: Option<String>,
    /// `content` or `none`.
    pub metadata: Option<String>,
    /// Free-form measured notes, one line each.
    pub notes: Vec<String>,
}

/// Failure while parsing a per-monitor state file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MonitorStateError {
    TooLarge,
    MissingEquals { line: usize },
    BadValue { line: usize, key: String },
    UnknownKey { line: usize, key: String },
}

impl std::fmt::Display for MonitorStateError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => out.write_str("file too large"),
            Self::MissingEquals { line } => write!(out, "line {line}: expected key = value"),
            Self::BadValue { line, key } => write!(out, "line {line}: bad {key} value"),
            Self::UnknownKey { line, key } => write!(out, "line {line}: unknown key {key}"),
        }
    }
}

impl std::error::Error for MonitorStateError {}

impl MonitorState {
    /// Parse a state file; any unknown key, bad value or overlong file is an error.
    pub fn parse(text: &str) -> Result<Self, MonitorStateError> {
        if text.len() > MAX_STATE_BYTES {
            return Err(MonitorStateError::TooLarge);
        }

        let mut state = Self::default();

        for (number, line) in text.lines().enumerate() {
            let line = line.trim();

            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            let at = number + 1;
            let (key, value) = line
                .split_once('=')
                .map(|(key, value)| (key.trim(), value.trim()))
                .ok_or(MonitorStateError::MissingEquals { line: at })?;
            let bad = || MonitorStateError::BadValue {
                line: at,
                key: key.to_owned(),
            };

            match key {
                "white" => {
                    state.white = Some(value.parse().ok().filter(|n| *n > 0).ok_or_else(bad)?);
                }
                "brightness" => {
                    state.brightness = Some(
                        value
                            .parse()
                            .ok()
                            .filter(|n| (1..=100).contains(n))
                            .ok_or_else(bad)?,
                    );
                }
                "gamut" if matches!(value, "native" | "srgb") => state.gamut = Some(value.into()),
                "metadata" if matches!(value, "content" | "none") => {
                    state.metadata = Some(value.into());
                }
                "note" => state.notes.push(value.chars().take(MAX_NOTE).collect()),
                "gamut" | "metadata" => return Err(bad()),
                _ => {
                    return Err(MonitorStateError::UnknownKey {
                        line: at,
                        key: key.to_owned(),
                    });
                }
            }
        }

        Ok(state)
    }

    /// The text [`parse`](Self::parse) reads back.
    pub fn render(&self) -> String {
        let mut text = String::from("# stilra per-monitor state; written by the brightness keys\n");
        let mut line = |key: &str, value: Option<String>| {
            if let Some(value) = value {
                text.push_str(key);
                text.push_str(" = ");
                text.push_str(&value);
                text.push('\n');
            }
        };

        line("white", self.white.map(|n| n.to_string()));
        line("brightness", self.brightness.map(|n| n.to_string()));
        line("gamut", self.gamut.clone());
        line("metadata", self.metadata.clone());

        for note in self
            .notes
            .iter()
            .skip(self.notes.len().saturating_sub(MAX_NOTES))
        {
            let note: String = note.chars().filter(|c| !c.is_control()).collect();
            line("note", Some(note));
        }

        text
    }
}

/// Inputs of the SDR white, strongest first.
#[derive(Clone, Copy, Debug, Default)]
pub struct WhiteInputs {
    /// `reference-white` in the config.
    pub configured: Option<f64>,
    /// Remembered per monitor.
    pub state: Option<f64>,
    /// EDID desired maximum frame-average luminance.
    pub frame_average: Option<f64>,
}
