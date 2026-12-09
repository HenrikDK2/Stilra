//! Durations written as a whole number and a unit, such as `600ms` or `10m`.

use crate::{Diagnostic, Word};
use std::time::Duration;

/// Time units a setting accepts, each a suffix with its length in nanoseconds.
/// Order matters: `ms` precedes `s` so `5ms` is not read as `5m` + `s`.
#[derive(Clone, Copy)]
pub struct Units(&'static [(&'static str, u64)]);

const NANOS_PER_MILLISECOND: u64 = 1_000_000;
const NANOS_PER_SECOND: u64 = 1_000_000_000;
const NANOS_PER_MINUTE: u64 = 60 * NANOS_PER_SECOND;
const NANOS_PER_HOUR: u64 = 60 * NANOS_PER_MINUTE;

impl Units {
    /// `ms`, `s` and `m`.
    pub const SHORT: Self = Self(&[
        ("ms", NANOS_PER_MILLISECOND),
        ("s", NANOS_PER_SECOND),
        ("m", NANOS_PER_MINUTE),
    ]);

    /// `ms`, `s`, `m` and `h`.
    pub const LONG: Self = Self(&[
        ("ms", NANOS_PER_MILLISECOND),
        ("s", NANOS_PER_SECOND),
        ("m", NANOS_PER_MINUTE),
        ("h", NANOS_PER_HOUR),
    ]);

    /// The suffixes joined for messages: `ms, s, m or h`.
    pub fn names(self) -> String {
        let names: Vec<_> = self.0.iter().map(|(name, _)| *name).collect();

        match names.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
            _ => names.join(""),
        }
    }
}

/// Why a duration did not parse.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DurationError {
    /// The text does not end in one of the units.
    MissingUnit,
    /// The count is not a whole number or the result overflows.
    Invalid,
}

/// Parses `text` into nanoseconds.
///
/// ```text
/// use stilra_config::{Units, parse_nanos};
///
/// assert_eq!(parse_nanos("600ms", Units::LONG), Ok(600_000_000));
/// assert_eq!(parse_nanos("2m", Units::SHORT), Ok(120_000_000_000));
/// assert!(parse_nanos("1h", Units::SHORT).is_err());
/// ```
pub fn parse_nanos(text: &str, units: Units) -> Result<u64, DurationError> {
    for &(suffix, nanos) in units.0 {
        let Some(count) = text.strip_suffix(suffix) else {
            continue;
        };

        return count
            .parse::<u64>()
            .ok()
            .and_then(|count| count.checked_mul(nanos))
            .ok_or(DurationError::Invalid);
    }

    Err(DurationError::MissingUnit)
}

/// What a duration setting accepts.
///
/// ```text
/// use stilra_config::{DurationRule, Line, Units, Word};
///
/// let line = Line { number: 1, source: "interval = 30" };
/// let value = Word { line, text: &line.source[11..] };
/// let rule = DurationRule::new(Units::LONG).label("interval").positive();
/// let problem = value.duration(&rule).unwrap_err();
/// assert_eq!(problem.suggestion.as_deref(), Some("30ms"));
/// ```
#[derive(Clone, Copy)]
pub struct DurationRule<'a> {
    units: Units,
    label: &'a str,
    positive: bool,
}

impl<'a> DurationRule<'a> {
    pub fn new(units: Units) -> Self {
        Self {
            units,
            label: "duration",
            positive: false,
        }
    }

    /// Names the setting in the message: "Invalid {label}."
    pub fn label(self, label: &'a str) -> Self {
        Self { label, ..self }
    }

    /// Rejects zero.
    pub fn positive(self) -> Self {
        Self {
            positive: true,
            ..self
        }
    }
}

impl Word<'_> {
    /// Parses the word as a duration. A bare number gets a `ms` suggestion when that is valid.
    pub fn duration(self, rule: &DurationRule) -> Result<Duration, Diagnostic> {
        let nanos = parse_nanos(self.text, rule.units).ok();

        if let Some(nanos) = nanos.filter(|&nanos| nanos > 0 || !rule.positive) {
            return Ok(Duration::from_nanos(nanos));
        }

        let expected = format!("a whole number with a unit: {}", rule.units.names());
        let mut diagnostic = self.error(format!("Invalid {}.", rule.label), expected);
        let fits_as_milliseconds = self.text.parse::<u64>().is_ok_and(|number| {
            number <= u64::MAX / NANOS_PER_MILLISECOND && (number > 0 || !rule.positive)
        });

        if fits_as_milliseconds {
            diagnostic.suggestion = Some(format!("{}ms", self.text));
        }

        Err(diagnostic)
    }
}
