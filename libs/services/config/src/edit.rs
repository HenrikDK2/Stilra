//! Layout-preserving edits: change settings of one block and leave every other
//! byte of the file (comments, spacing, line endings, other blocks) alone.

use crate::{block_header, monitor_header, uncomment_color_value};
use std::{
    error::Error,
    fmt::{self, Write as _},
    io,
};

/// Indent of settings added to a block.
const INDENT: &str = "    ";

/// Why a block could not be edited.
#[derive(Debug)]
pub enum EditError {
    /// The block name appears more than once, so the target is ambiguous.
    DuplicateBlock(String),
    /// The block has no closing `}`.
    UnclosedBlock(String),
    /// A block name, key, or value contains characters that could break or inject config syntax.
    InvalidSetting(String),
    /// Reading or writing the file failed.
    Io(io::Error),
}

impl fmt::Display for EditError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateBlock(block) => write!(formatter, "duplicate {block} block"),
            Self::UnclosedBlock(block) => write!(formatter, "unclosed {block} block"),
            Self::InvalidSetting(detail) => write!(formatter, "invalid config setting: {detail}"),
            Self::Io(error) => error.fmt(formatter),
        }
    }
}

impl Error for EditError {}

impl From<io::Error> for EditError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

fn validate_settings<V: AsRef<str>>(block: &str, settings: &[(&str, V)]) -> Result<(), EditError> {
    if block.is_empty()
        || block.contains(|c: char| c.is_whitespace() || c.is_control() || "{}#=".contains(c))
    {
        return Err(EditError::InvalidSetting("invalid block name".into()));
    }

    for (key, value) in settings {
        if key.is_empty()
            || key.contains(|c: char| c.is_whitespace() || c.is_control() || "{}#=".contains(c))
        {
            return Err(EditError::InvalidSetting("invalid setting key".into()));
        }

        if value.as_ref().contains(['\r', '\n', '\0']) {
            return Err(EditError::InvalidSetting(format!(
                "setting {key} contains a newline or NUL"
            )));
        }
    }

    Ok(())
}

/// Sets `settings` in the unnamed top-level `block` of `source` and returns the new text.
///
/// A setting that exists keeps its line, comment and spacing; only its value changes.
/// Missing settings are appended before the block's `}`, and a missing block is
/// appended to the file. Line endings follow the file (`\r\n` if it uses them).
///
/// ```text
/// use stilra_config::set_block_settings;
///
/// let source = "output {\n    peak = 800 # nits\n}\n";
/// let edited = set_block_settings(source, "output", &[("peak", "950"), ("min", "0.1")]).unwrap();
/// assert_eq!(edited, "output {\n    peak = 950 # nits\n    min = 0.1\n}\n");
///
/// let created = set_block_settings("# mine\n", "output", &[("peak", "950")]).unwrap();
/// assert_eq!(created, "# mine\noutput {\n    peak = 950\n}\n");
/// ```
pub fn set_block_settings<V: AsRef<str>>(
    source: &str,
    block: &str,
    settings: &[(&str, V)],
) -> Result<String, EditError> {
    validate_settings(block, settings)?;

    apply(source, block, settings)
}

/// Whether two headers open the same block; a monitor's name counts with or without quotes.
pub(super) fn same_header(left: &str, right: &str) -> bool {
    left == right || monitor_header(left).is_some_and(|block| monitor_header(right) == Some(block))
}

/// Sets `key` in the block of the monitor `output`, or in the shared block without a name.
pub(super) fn set_output(
    source: &str,
    output: &str,
    key: &str,
    value: &str,
) -> Result<String, EditError> {
    let settings = [(key, value)];
    validate_settings("output", &settings)?;

    if output.is_empty() {
        return apply(source, "output", &settings);
    }

    let header = if output.contains(char::is_whitespace) {
        format!("output \"{output}\"")
    } else {
        format!("output {output}")
    };

    // The name must come back from the file as it was given, and open one block.
    if output.contains(|c: char| c.is_control() || "{}#=".contains(c))
        || monitor_header(&header) != Some(("output", Some(output)))
    {
        return Err(EditError::InvalidSetting("invalid output name".into()));
    }

    apply(source, &header, &settings)
}

fn apply<V: AsRef<str>>(
    source: &str,
    block: &str,
    settings: &[(&str, V)],
) -> Result<String, EditError> {
    let mut editor = Editor {
        block,
        settings,
        newline: if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        },
        out: String::with_capacity(source.len()),
        seen: vec![false; settings.len()],
        inside: false,
        nested: 0,
        found: false,
    };

    for line in source.split_inclusive('\n') {
        editor.line(line)?;
    }

    editor.finish(source)
}

/// State while copying the file line by line.
struct Editor<'a, V> {
    block: &'a str,
    settings: &'a [(&'a str, V)],
    newline: &'static str,
    out: String,
    /// Which settings were rewritten in place.
    seen: Vec<bool>,
    /// The cursor is between the block's `{` and `}`.
    inside: bool,
    nested: usize,
    found: bool,
}

impl<V: AsRef<str>> Editor<'_, V> {
    fn line(&mut self, line: &str) -> Result<(), EditError> {
        let code = uncomment_color_value(line.trim_end_matches(['\r', '\n']));
        let text = code.trim();

        if let Some(header) = block_header(text) {
            let closed = text.ends_with('}');

            if !self.inside && self.nested == 0 && same_header(header.trim(), self.block) {
                return self.open(line, code, closed);
            }

            self.nested += usize::from(!closed);
        }

        if text == "}" {
            if self.nested > 0 {
                self.nested -= 1;
            } else if self.inside {
                self.append_missing();
                self.inside = false;
            }
        } else if self.inside && self.nested == 0 && self.assign(line, code) {
            return Ok(());
        }

        self.out.push_str(line);

        Ok(())
    }

    /// Handles the block's header line; `closed` when it ends in `}` on the same line.
    fn open(&mut self, line: &str, code: &str, closed: bool) -> Result<(), EditError> {
        if self.found {
            return Err(EditError::DuplicateBlock(self.block.into()));
        }

        self.found = true;
        self.inside = !closed;

        if closed {
            let close = code.rfind('}').expect("a closed block ends in a brace");
            self.out.push_str(&line[..close]);
            self.out.push_str(self.newline);
            self.append_missing();
            self.out.push_str(&line[close..]);
        } else {
            self.out.push_str(line);
        }

        Ok(())
    }

    /// Rewrites the value of a known setting in place; returns whether `code` was one.
    fn assign(&mut self, line: &str, code: &str) -> bool {
        let Some((key, value)) = code.split_once('=') else {
            return false;
        };

        let Some(index) = self
            .settings
            .iter()
            .position(|(name, _)| *name == key.trim())
        else {
            return false;
        };

        let start = key.len() + 1 + (value.len() - value.trim_start().len());
        let end = start + value.trim().len();
        self.out.push_str(&line[..start]);
        self.out.push_str(self.settings[index].1.as_ref());
        self.out.push_str(&line[end..]);
        self.seen[index] = true;

        true
    }

    fn append_missing(&mut self) {
        for ((key, value), seen) in self.settings.iter().zip(&self.seen) {
            if !seen {
                let value = value.as_ref();
                let newline = self.newline;
                let _ = write!(self.out, "{INDENT}{key} = {value}{newline}");
            }
        }
    }

    fn finish(mut self, source: &str) -> Result<String, EditError> {
        if self.inside {
            return Err(EditError::UnclosedBlock(self.block.into()));
        }

        if !self.found {
            if !source.is_empty() && !source.ends_with('\n') {
                self.out.push_str(self.newline);
            }

            self.out.push_str(self.block);
            self.out.push_str(" {");
            self.out.push_str(self.newline);
            self.append_missing();
            self.out.push('}');
            self.out.push_str(self.newline);
        }

        Ok(self.out)
    }
}

/// For `io::Result` edges: a write failure keeps its kind, a malformed file is invalid data.
impl From<EditError> for io::Error {
    fn from(error: EditError) -> Self {
        match error {
            EditError::Io(error) => error,
            error => Self::new(io::ErrorKind::InvalidData, error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EditError, set_block_settings};

    #[test]
    fn set_block_settings_rejects_newlines_and_nul_in_values() {
        let source = "panel {\n    dock = foot\n}\n";
        for bad in ["foot\nstartup = evil", "foot\rstartup = evil", "foot\0bar"] {
            let err = set_block_settings(source, "panel", &[("dock", bad)]).unwrap_err();
            assert!(
                matches!(err, EditError::InvalidSetting(_)),
                "expected InvalidSetting for {bad:?}, got {err}"
            );
        }
    }

    #[test]
    fn set_block_settings_rejects_invalid_block_or_key_names() {
        let source = "";
        for bad_block in ["", "panel\nexec", "panel {", "panel}"] {
            assert!(matches!(
                set_block_settings(source, bad_block, &[("dock", "foot")]),
                Err(EditError::InvalidSetting(_))
            ));
        }
        for bad_key in ["", "dock\nfoo", "dock=1", "dock#comment", "dock}"] {
            assert!(matches!(
                set_block_settings(source, "panel", &[(bad_key, "foot")]),
                Err(EditError::InvalidSetting(_))
            ));
        }
    }

    #[test]
    fn set_block_settings_replaces_hex_color_values_without_corruption() {
        let source = "\
theme {
    accent = #3584e4 # blue
    surface = #1e1e2e
    # muted = #aaaaaa
}
";
        let edited = set_block_settings(
            source,
            "theme",
            &[
                ("accent", "#ff5500"),
                ("surface", "#11111b"),
                ("muted", "#cccccc"),
            ],
        )
        .unwrap();
        assert_eq!(
            edited,
            "\
theme {
    accent = #ff5500 # blue
    surface = #11111b
    # muted = #aaaaaa
    muted = #cccccc
}
"
        );
    }
}
