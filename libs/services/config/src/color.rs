//! `#rrggbb` and `#rrggbbaa` color values.

use crate::{Diagnostic, Word};
use stilra_color::Rgba;

/// Which hex forms a color setting accepts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Alpha {
    /// Only `#rrggbb`.
    Never,
    /// `#rrggbb` or `#rrggbbaa`.
    Optional,
}

/// A parsed color: straight alpha, stored as `0xRRGGBBAA`.
///
/// ```text
/// use stilra_config::{Alpha, Color};
///
/// let accent = Color::parse("#3584e4", Alpha::Never).unwrap();
/// assert_eq!(accent.rgb(), 0x3584e4);
/// assert_eq!(accent.rgba(), 0x3584e4ff);
///
/// let glass = Color::parse("#10101080", Alpha::Optional).unwrap();
/// assert_eq!(glass.rgba(), 0x10101080);
/// assert!(Color::parse("#10101080", Alpha::Never).is_none());
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Color(Rgba);

impl Color {
    /// Parses `text`, which must be the whole value: `#` then 6 hex digits, or 8 when
    /// `alpha` allows. A missing alpha means opaque.
    pub fn parse(text: &str, alpha: Alpha) -> Option<Self> {
        let digits = text.strip_prefix('#')?.len();

        match digits {
            6 => {}
            8 if alpha == Alpha::Optional => {}
            _ => return None,
        }

        Rgba::parse_hex(text).map(Self)
    }

    /// The color as `0xRRGGBBAA`.
    pub fn rgba(self) -> u32 {
        self.0.to_u32()
    }

    /// The color as `0xRRGGBB`, alpha dropped.
    pub fn rgb(self) -> u32 {
        self.0.to_u32() >> 8
    }

    /// The color as a shared straight-alpha value.
    pub fn as_rgba(self) -> Rgba {
        self.0
    }
}

impl Word<'_> {
    /// Parses the word as a color. `label` names the setting in the message
    /// ("Invalid {label} color."); a missing `#` or a `#rgb` shorthand gets a suggested fix.
    ///
    /// ```text
    /// use stilra_config::{Alpha, Line, Word};
    ///
    /// let line = Line { number: 1, source: "color = abc" };
    /// let value = Word { line, text: &line.source[8..] };
    /// let problem = value.color("wallpaper", Alpha::Never).unwrap_err();
    /// assert_eq!(problem.suggestion.as_deref(), Some("#aabbcc"));
    /// ```
    pub fn color(self, label: &str, alpha: Alpha) -> Result<Color, Diagnostic> {
        if let Some(color) = Color::parse(self.text, alpha) {
            return Ok(color);
        }

        let expected = match alpha {
            Alpha::Never => "#rrggbb",
            Alpha::Optional => "#rrggbb or #rrggbbaa",
        };

        let mut diagnostic = self.error(format!("Invalid {label} color."), expected);
        diagnostic.suggestion = color_fix(self.text, alpha);

        Err(diagnostic)
    }
}

/// Suggests `#rrggbb` for a color missing its `#` or written as `#rgb`.
fn color_fix(text: &str, alpha: Alpha) -> Option<String> {
    let digits = text.trim_start_matches('#');

    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }

    match digits.len() {
        6 => Some(format!("#{digits}")),
        8 if alpha == Alpha::Optional => Some(format!("#{digits}")),
        3 => {
            let doubled: String = digits.chars().flat_map(|digit| [digit, digit]).collect();
            Some(format!("#{doubled}"))
        }
        _ => None,
    }
}
