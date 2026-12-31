//! Source and option syntax shared by the grants file and the picker.
//!
//! Grammar (phase1 `### Restore data`):
//! `output:<name>`, `region:<output>:<x>,<y>,<w>,<h>[:pin=<app id>]`,
//! `ultrawide:<output>:center|left|right`, `toplevel:<app id>:<title glob>`.
//! Options: comma list of `cursor=`, `resize=`, `size=`, `fps=`, `switch=yes`.
use std::fmt;

/// ScreenCast `source_type` bit for a monitor-like stream.
pub const SOURCE_MONITOR: u32 = 1;

/// ScreenCast `source_type` bit for a window stream.
pub const SOURCE_WINDOW: u32 = 2;

/// Logical-pixel rectangle, output-local.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UltrawidePart {
    Center,
    Left,
    Right,
}

impl UltrawidePart {
    fn name(self) -> &'static str {
        match self {
            Self::Center => "center",
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "center" => Some(Self::Center),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            _ => None,
        }
    }
}

/// What a session captures. A grant stores this; restore_data never does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Output {
        name: String,
    },
    Region {
        output: String,
        rect: Rect,
        pin: Option<String>,
    },
    Ultrawide {
        output: String,
        part: UltrawidePart,
    },
    Toplevel {
        app_id: String,
        title_glob: String,
        handle: Option<u32>,
    },
}

impl Source {
    pub fn parse(text: &str) -> Option<Self> {
        let (kind, rest) = text.split_once(':')?;

        let source = match kind {
            "output" => Self::Output {
                name: name(rest)?.into(),
            },
            "region" => parse_region(rest)?,
            "ultrawide" => {
                let (output, part) = rest.split_once(':')?;

                Self::Ultrawide {
                    output: name(output)?.into(),
                    part: UltrawidePart::parse(part)?,
                }
            }
            "toplevel" => {
                let (app_id, title_glob) = rest.split_once(':')?;
                // The app id holds no `:`, so the first one splits it; a title may.
                let app_id = name(app_id)?;

                Self::Toplevel {
                    app_id: app_id.into(),
                    title_glob: title_glob.into(),
                    handle: None,
                }
            }
            _ => return None,
        };

        Some(source)
    }

    /// Drop the picker handle before using this source as a persistent key.
    pub fn forget_handle(&mut self) {
        if let Self::Toplevel { handle, .. } = self {
            *handle = None;
        }
    }

    /// ScreenCast `source_type` reported for this source's stream.
    pub fn source_type(&self) -> u32 {
        match self {
            Self::Toplevel { .. } => SOURCE_WINDOW,
            _ => SOURCE_MONITOR,
        }
    }

    /// Short human label for toasts and the restore_data `label` hint.
    pub fn label(&self) -> String {
        match self {
            Self::Output { name } => name.clone(),
            Self::Region { output, rect, .. } => {
                format!("{output} {}x{}", rect.width, rect.height)
            }
            Self::Ultrawide { output, part } => format!("{output} {}", part.name()),
            Self::Toplevel {
                app_id, title_glob, ..
            } if title_glob.is_empty() => app_id.clone(),
            Self::Toplevel { title_glob, .. } => title_label(title_glob),
        }
    }
}

/// Quote metacharacters so remembering a picker choice keeps its literal title.
pub fn literal_title(title: &str) -> String {
    let mut glob = String::new();

    for ch in title.chars() {
        if matches!(ch, '*' | '?' | '\\') {
            glob.push('\\');
        }

        glob.push(ch);
    }

    glob
}

fn title_label(glob: &str) -> String {
    let mut chars = glob.chars();
    let mut title = String::new();

    while let Some(ch) = chars.next() {
        title.push(if ch == '\\' {
            chars.next().unwrap_or(ch)
        } else {
            ch
        });
    }

    title
}

/// Names that the grammar would split must not appear in output names.
fn name(text: &str) -> Option<&str> {
    let valid = !text.is_empty() && !text.contains(':');

    valid.then_some(text)
}

fn parse_region(text: &str) -> Option<Source> {
    let mut parts = text.splitn(3, ':');
    let output = name(parts.next()?)?;
    let numbers: Vec<&str> = parts.next()?.split(',').collect();

    let [x, y, width, height] = numbers[..] else {
        return None;
    };

    let pin = match parts.next() {
        None => None,
        Some(pin) => Some(pin.strip_prefix("pin=")?.to_owned()),
    };

    let rect = Rect {
        x: x.parse().ok()?,
        y: y.parse().ok()?,
        width: width.parse().ok().filter(|&width| width > 0)?,
        height: height.parse().ok().filter(|&height| height > 0)?,
    };

    Some(Source::Region {
        output: output.into(),
        rect,
        pin,
    })
}

impl fmt::Display for Source {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Output { name } => write!(formatter, "output:{name}"),
            Self::Region { output, rect, pin } => {
                write!(
                    formatter,
                    "region:{output}:{},{},{},{}",
                    rect.x, rect.y, rect.width, rect.height
                )?;

                match pin {
                    Some(app_id) => write!(formatter, ":pin={app_id}"),
                    None => Ok(()),
                }
            }
            Self::Ultrawide { output, part } => {
                write!(formatter, "ultrawide:{output}:{}", part.name())
            }
            Self::Toplevel {
                app_id, title_glob, ..
            } => {
                write!(formatter, "toplevel:{app_id}:{title_glob}")
            }
        }
    }
}

/// Per-grant stream options. `None` means the config default applies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub cursor: Option<String>,
    pub resize: Option<String>,
    pub size: Option<String>,
    pub fps: Option<u32>,
    pub switchable: bool,
}

impl Options {
    /// Unknown keys or values make the whole list invalid (fail closed).
    pub fn parse(text: &str) -> Option<Self> {
        let mut options = Self::default();

        for item in text.split(',').filter(|item| !item.is_empty()) {
            let (key, value) = item.split_once('=')?;

            match key {
                "cursor" if matches!(value, "hidden" | "embedded" | "metadata") => {
                    options.cursor = Some(value.into())
                }
                "resize" if matches!(value, "fit" | "resize") => {
                    options.resize = Some(value.into())
                }
                "size" if valid_size(value) => options.size = Some(value.into()),
                "fps" => options.fps = Some(value.parse().ok().filter(|&fps| fps > 0)?),
                "switch" if value == "yes" => options.switchable = true,
                _ => return None,
            }
        }

        Some(options)
    }
}

fn valid_size(text: &str) -> bool {
    if matches!(text, "native" | "half" | "1080p") {
        return true;
    }

    let Some((width, height)) = text.split_once('x') else {
        return false;
    };

    let positive = |number: &str| number.parse::<u32>().is_ok_and(|number| number > 0);

    positive(width) && positive(height)
}

impl fmt::Display for Options {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        let mut items = Vec::new();

        if let Some(cursor) = &self.cursor {
            items.push(format!("cursor={cursor}"));
        }

        if let Some(resize) = &self.resize {
            items.push(format!("resize={resize}"));
        }

        if let Some(size) = &self.size {
            items.push(format!("size={size}"));
        }

        if let Some(fps) = self.fps {
            items.push(format!("fps={fps}"));
        }

        if self.switchable {
            items.push("switch=yes".into());
        }

        formatter.write_str(&items.join(","))
    }
}

/// A picked or restored choice: what to capture and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub source: Source,
    pub options: Options,
}

impl Selection {
    /// True when the grants file syntax reads this selection back unchanged
    /// (an app id or output name with `:` does not).
    pub fn round_trips(&self) -> bool {
        let source = Source::parse(&self.source.to_string());
        let options = Options::parse(&self.options.to_string());

        source.as_ref() == Some(&self.source) && options.as_ref() == Some(&self.options)
    }
}

#[cfg(test)]
mod tests {
    use super::{Options, Selection, Source};

    #[test]
    fn window_title_with_colon_round_trips() {
        let selection = Selection {
            source: Source::Toplevel {
                app_id: "org.example.Editor".into(),
                title_glob: "notes: draft*".into(),
                handle: None,
            },
            options: Options::default(),
        };

        assert!(selection.round_trips());
    }
}
