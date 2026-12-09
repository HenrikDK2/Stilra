//! Appearance read from the user's config: theme tokens and font families.

use crate::Theme;
use std::path::Path;
use stilra_config::{block_settings, default_path, load_block, read_to_string};

const DEFAULT_THEME: &str = include_str!("default-theme.conf");

/// Body font family used when the config names none.
pub const DEFAULT_FONT: &str = "Inter";

/// Monospace font family used when the config names none.
pub const DEFAULT_MONO: &str = "Noto Sans Mono";

/// Shared appearance from `theme { }` and the font families in `panel { }`.
///
/// ```text
/// use stilra_ui::Look;
///
/// let look = Look::parse("theme {\n  accent = #3584e4\n}\n");
/// assert_eq!(look.theme.accent, stilra_ui::Rgba::opaque(0x35, 0x84, 0xe4));
/// assert_eq!(look.font, stilra_ui::look::DEFAULT_FONT);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub theme: Theme,
    pub font: String,
    pub mono: String,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            font: DEFAULT_FONT.into(),
            mono: DEFAULT_MONO.into(),
        }
    }
}

impl Look {
    /// Ensures the shared theme block exists and returns the configuration text.
    pub fn load_theme(path: Option<&Path>) -> std::io::Result<String> {
        load_block(path, "theme", DEFAULT_THEME)
    }

    /// Reads the default config file (`$XDG_CONFIG_HOME/stilra/config`); defaults
    /// when it is missing or unreadable.
    pub fn load() -> Self {
        default_path().map_or_else(Self::default, |path| Self::load_from(&path))
    }

    pub fn load_from(path: &Path) -> Self {
        let source = read_to_string(path).unwrap_or_else(|_| DEFAULT_THEME.to_owned());

        Self::parse(&source)
    }

    pub fn parse(source: &str) -> Self {
        let mut look = Self {
            theme: Theme::parse(source, "stilra"),
            ..Self::default()
        };

        for (key, value) in block_settings(source, "panel") {
            match (key, value) {
                ("font", font) if !font.is_empty() => look.font = font.into(),
                ("mono", mono) if !mono.is_empty() => look.mono = mono.into(),
                _ => {}
            }
        }

        look
    }
}
