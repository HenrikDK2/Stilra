//! Diagnostics pointing at the configuration text they explain, and their messages.

/// A configuration problem at a span of one source line.
#[derive(Debug)]
pub struct Diagnostic {
    /// 1-based line number.
    pub line: usize,
    /// 1-based column, counted in characters.
    pub column: usize,
    /// Span width in characters, at least 1.
    pub width: usize,
    pub source: String,
    pub message: String,
    pub expected: String,
    pub suggestion: Option<String>,
}

impl Diagnostic {
    pub fn encoding(line: usize, column: usize, source: &str) -> Self {
        Self {
            line,
            column,
            width: 1,
            source: source.into(),
            message: "This character is not valid UTF-8.".into(),
            expected: "text saved as UTF-8".into(),
            suggestion: None,
        }
    }

    /// Renders the diagnostic with the source line and a `^` marker under the span.
    pub fn format(&self, file: &str) -> String {
        let suggestion = self
            .suggestion
            .as_ref()
            .map(|s| format!("\ndid you mean '{s}'?"))
            .unwrap_or_default();
        format!(
            "{file}:{}:{}: {}\n{}\n{}{}\nexpected {}{suggestion}",
            self.line,
            self.column,
            self.message,
            self.source,
            self.source
                .chars()
                .take(self.column - 1)
                .map(|c| if c == '\t' { c } else { ' ' })
                .collect::<String>(),
            "^".repeat(self.width),
            self.expected
        )
    }
}

/// One source line with its 1-based number.
#[derive(Clone, Copy)]
pub(super) struct Line<'a> {
    pub(super) number: usize,
    pub(super) source: &'a str,
}

/// A slice of a source line; diagnostics built from it point at `text`.
/// Invariant: `text` lies inside `line.source`.
#[derive(Clone, Copy)]
pub(super) struct Word<'a> {
    pub(super) line: Line<'a>,
    pub(super) text: &'a str,
}

impl<'a> Word<'a> {
    /// Narrows the word to `text`, which must be a slice of the same line.
    pub(super) fn part(self, text: &'a str) -> Self {
        Self { text, ..self }
    }

    pub(super) fn width_error(self) -> Diagnostic {
        self.error(
            format!("'{}' is not a positive column width.", self.text),
            "a positive number such as 25 or 25%",
        )
    }

    pub(super) fn duplicate_block(self) -> Diagnostic {
        self.error(
            format!("'{}' is already defined.", self.text),
            "a unique block name",
        )
    }

    pub(super) fn problem(self, (message, expected): (&str, &str)) -> Diagnostic {
        self.error(message, expected)
    }

    pub(super) fn error(
        self,
        message: impl Into<String>,
        expected: impl Into<String>,
    ) -> Diagnostic {
        let offset = self.text.as_ptr() as usize - self.line.source.as_ptr() as usize;
        Diagnostic {
            line: self.line.number,
            column: self.line.source[..offset].chars().count() + 1,
            width: self.text.chars().count().max(1),
            source: self.line.source.to_owned(),
            message: message.into(),
            expected: expected.into(),
            suggestion: None,
        }
    }

    /// Reports a name that is not one of `names`, suggesting the closest within two edits.
    pub(super) fn unknown(self, kind: &str, names: &[&str]) -> Diagnostic {
        let message = format!("'{}' is not {kind}.", self.text);
        let mut diagnostic = self.error(message, names.join(", "));
        diagnostic.suggestion = names
            .iter()
            .map(|n| {
                (
                    distance(&self.text.to_ascii_lowercase(), &n.to_ascii_lowercase()),
                    n,
                )
            })
            .filter(|(dist, n)| *dist <= 2 && *dist < n.len())
            .min_by_key(|(dist, _)| *dist)
            .map(|(_, n)| n.to_string());

        diagnostic
    }
}

/// Levenshtein edit distance between two strings, by bytes.
/// Keeps one row of the edit matrix: `row[i]` is the distance from the processed
/// prefix of `from` to the first `i` bytes of `to`.
fn distance(from: &str, to: &str) -> usize {
    let mut row: Vec<_> = (0..=to.len()).collect();

    for from_byte in from.bytes() {
        let mut diagonal = row[0];
        row[0] += 1;

        for (i, to_byte) in to.bytes().enumerate() {
            let above = row[i + 1];
            let substitution = diagonal + usize::from(from_byte != to_byte);
            let insertion = row[i] + 1;
            let deletion = above + 1;
            row[i + 1] = substitution.min(insertion).min(deletion);
            diagonal = above;
        }
    }

    row[to.len()]
}

pub(super) const DUP_MOD: (&str, &str) = (
    "This modifier appears twice.",
    "each modifier once, followed by a key",
);
pub(super) const EMPTY_APP: (&str, &str) = (
    "This app has no settings.",
    "an app setting such as workspace = 1",
);
pub(super) const MISSING_COLUMNS: (&str, &str) =
    ("This layout needs column widths.", "columns = 50% 50%");
pub(super) const WORKSPACE: (&str, &str) =
    ("Choose a workspace from 1 to 10.", "a number from 1 to 10");
pub(super) const DUP_BIND: (&str, &str) =
    ("This shortcut appears twice.", "one entry per shortcut");
pub(super) const STRAY_CLOSE: (&str, &str) =
    ("This '}' has no opening block.", "a setting or block");
pub(super) const UNCLOSED_BLOCK: (&str, &str) = (
    "This block is missing its closing '}'.",
    "'}' before the next block",
);
pub(super) const HEADER: (&str, &str) = (
    "Check the name before '{'.",
    concat!(
        "layout <name> {, app <app-id> {, keybinds {, gaps {, window {, output {, ",
        "panel {, theme {, wallpaper {, screenshare {, or exclude [preset] { inside screenshare",
    ),
);
pub(super) const NESTED_ONLY: (&str, &str) = (
    "Put exclude blocks inside screenshare { }.",
    "exclude { inside a screenshare block",
);
pub(super) const EXCLUDE_MATCH: (&str, &str) = (
    "This exclude rule needs one match key.",
    "app-id = ..., title = ... or layer = ...",
);
pub(super) const EXCLUDE_TWO_MATCHES: (&str, &str) = (
    "Use only one match key in each exclude block.",
    "one of app-id, title or layer",
);
pub(super) const PRESET_MATCH: (&str, &str) = (
    "A preset already chooses what to exclude.",
    "only mode = mask inside an exclude preset",
);
pub(super) const BLUR_APP_ID: (&str, &str) = ("Blur works only with app-id rules.", "mode = mask");
pub(super) const EXCLUDE_MODE: (&str, &str) = ("Choose mask or blur.", "mask or blur");
pub(super) const MATCH_WILDCARD: (&str, &str) = (
    "Put wildcards only at the ends of the value.",
    "a value such as org.keepassxc.* or *Private Browsing*",
);
pub(super) const WILDCARD: (&str, &str) = (
    "Put wildcards only at the ends of the app id.",
    "an app id such as *chat or chat*",
);
pub(super) const MISSING_EQUALS: (&str, &str) = (
    "This line needs '=' or an opening '{'.",
    "name = value or a block header ending in '{'",
);
pub(super) const MISSING_VALUE: (&str, &str) =
    ("Type a value after '='.", "a value on the same line");
pub(super) const DUP_SETTING: (&str, &str) =
    ("This setting appears twice.", "one entry for each setting");
pub(super) const UNCLOSED_EOF: (&str, &str) = (
    "This block is missing its closing '}'.",
    "'}' on its own line",
);
pub(super) const COMMAND_EXPECTED: &str = "a command with optional arguments";
pub(super) const EXTRA_ARGS: &str = "Remove the extra words after this action.";
pub(super) const NO_ARGS: &str = "This action takes no other words.";
pub(super) const SPAWN_COMMAND: &str = "Write the program to run after spawn.";
pub(super) const MIDDLE: &str = "'middle' needs exactly three columns.";
pub(super) const KEY_NAME: &str = "a US key name or code<N> (evdev)";
pub(super) const KEY: &str = "a key name";
pub(super) const MODIFIER: &str = "a modifier";
pub(super) const COLUMN: &str = "a column in this layout";
pub(super) const EMPTY: &str = "an empty-column setting";
pub(super) const ACTION: &str = "an action";
pub(super) const DIRECTION: &str = "a direction";
pub(super) const CYCLE: &str = "a layout action";
pub(super) const SHARE: &str = "a share action";
pub(super) const SETTING: &str = "a setting here";
pub(super) const BLOCK: &str = "a block name";
pub(super) const PRESET: &str = "an exclude preset";
