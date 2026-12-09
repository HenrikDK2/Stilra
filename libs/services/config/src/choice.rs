//! Booleans, whole numbers and named choices.

use crate::{Diagnostic, Word};
use std::{fmt::Display, ops::RangeInclusive, str::FromStr};

impl Word<'_> {
    /// Reads a two-word flag such as `yes`/`no` or `on`/`off`. `kind` completes
    /// "'x' is not {kind}." for anything else, with a nearest-word suggestion.
    ///
    /// ```text
    /// use stilra_config::{Line, Word};
    ///
    /// let line = Line { number: 1, source: "floating = yes" };
    /// let value = Word { line, text: &line.source[11..] };
    /// assert_eq!(value.flag("a floating setting", "yes", "no").unwrap(), true);
    /// ```
    pub fn flag(self, kind: &str, on: &str, off: &str) -> Result<bool, Diagnostic> {
        self.choice(kind, &[(on, true), (off, false)])
    }

    /// Picks the value paired with the word's text. Unknown text is reported with
    /// the names listed and the closest one suggested.
    ///
    /// ```text
    /// use stilra_config::{Line, Word};
    ///
    /// let line = Line { number: 1, source: "week = isp" };
    /// let value = Word { line, text: &line.source[7..] };
    /// let problem = value.choice("a week style", &[("iso", 1), ("none", 0)]).unwrap_err();
    /// assert_eq!(problem.suggestion.as_deref(), Some("iso"));
    /// ```
    pub fn choice<T: Copy>(self, kind: &str, choices: &[(&str, T)]) -> Result<T, Diagnostic> {
        match choices.iter().find(|(name, _)| *name == self.text) {
            Some(&(_, value)) => Ok(value),
            None => {
                let names: Vec<_> = choices.iter().map(|(name, _)| *name).collect();

                Err(self.unknown(kind, &names))
            }
        }
    }

    /// Parses a whole number inside `range`. `label` completes "Enter {label}."
    ///
    /// ```text
    /// use stilra_config::{Line, Word};
    ///
    /// let line = Line { number: 1, source: "peak = 5000" };
    /// let value = Word { line, text: &line.source[7..] };
    /// let problem = value.int("peak in nits", 80..=1000u16).unwrap_err();
    /// assert_eq!(problem.message, "Enter peak in nits.");
    /// assert_eq!(problem.expected, "80 to 1000");
    /// ```
    pub fn int<T>(self, label: &str, range: RangeInclusive<T>) -> Result<T, Diagnostic>
    where
        T: FromStr + PartialOrd + Display,
    {
        match self.text.parse::<T>() {
            Ok(number) if range.contains(&number) => Ok(number),
            _ => {
                let expected = format!("{} to {}", range.start(), range.end());

                Err(self.error(format!("Enter {label}."), expected))
            }
        }
    }
}
