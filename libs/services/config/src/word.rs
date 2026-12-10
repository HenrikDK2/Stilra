//! Source positions: a line and a slice of it that diagnostics point at.

use crate::Diagnostic;

/// One source line with its 1-based number.
#[derive(Clone, Copy)]
pub struct Line<'a> {
    pub number: usize,
    pub source: &'a str,
}

/// A slice of a source line; diagnostics built from it point at `text`.
/// Invariant: `text` lies inside `line.source`.
///
/// ```text
/// use stilra_config::{Line, Word};
///
/// let line = Line { number: 1, source: "gap = four" };
/// let value = Word { line, text: &line.source[6..] };
/// let problem = value.error("'four' is not a number.", "a whole number");
/// assert_eq!(problem.column, 7);
/// assert_eq!(problem.width, 4);
/// ```
#[derive(Clone, Copy)]
pub struct Word<'a> {
    pub line: Line<'a>,
    pub text: &'a str,
}

impl<'a> Word<'a> {
    /// Narrows the word to `text`, which must be a slice of the same line.
    pub fn part(self, text: &'a str) -> Self {
        Self { text, ..self }
    }

    /// Reports the word with a `(message, expected)` pair, the shape of a diagnostic constant.
    pub fn problem(self, (message, expected): (&str, &str)) -> Diagnostic {
        self.error(message, expected)
    }

    /// Reports the word with a message and a description of what was expected.
    pub fn error(self, message: impl Into<String>, expected: impl Into<String>) -> Diagnostic {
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
    /// `kind` completes the message "'x' is not {kind}."
    pub fn unknown(self, kind: &str, names: &[&str]) -> Diagnostic {
        let message = format!("'{}' is not {kind}.", self.text);
        let mut diagnostic = self.error(message, choices(names));
        diagnostic.suggestion = closest(self.text, names);

        diagnostic
    }
}

/// Longest list of names spelled out in a diagnostic.
const CHOICES_SHOWN: usize = 6;

/// The names as a sentence for a short list; a long one reads as a wall of words, so
/// it is summed up instead and the suggestion carries the likely fix.
fn choices(names: &[&str]) -> String {
    match names {
        [] => "a known name".to_owned(),
        [one] => (*one).to_owned(),
        [rest @ .., last] if names.len() <= CHOICES_SHOWN => {
            format!("{} or {last}", rest.join(", "))
        }
        _ => format!("one of {} known names; check the spelling", names.len()),
    }
}

/// Returns the name nearest to `text` within two edits, ignoring case.
fn closest(text: &str, names: &[&str]) -> Option<String> {
    let text = text.to_ascii_lowercase();

    names
        .iter()
        .map(|name| (distance(&text, &name.to_ascii_lowercase()), name))
        .filter(|(dist, name)| *dist <= 2 && *dist < name.len())
        .min_by_key(|(dist, _)| *dist)
        .map(|(_, name)| (*name).to_owned())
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
