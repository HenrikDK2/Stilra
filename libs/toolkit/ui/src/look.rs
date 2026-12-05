//! Appearance read from the user's config: theme tokens and font families.

use crate::{Theme, theme::Token};
use std::{fs, path::Path};
use stilra_config::{
    Alpha, Color, block_header, default_path, load_block, uncomment, uncomment_color_value,
};

const DEFAULT_THEME: &str = include_str!("default-theme.conf");

/// Body font family used when the config names none.
pub const DEFAULT_FONT: &str = "Noto Sans";

/// Monospace font family used when the config names none.
pub const DEFAULT_MONO: &str = "Noto Sans Mono";

/// Theme colors and font families every Stilra surface shares: `panel { theme,
/// font, mono }` and the `theme { }` token overrides of the config file.
/// Invalid lines are skipped silently; the panel reports them.
///
/// ```
/// use stilra_ui::Look;
///
/// let look = Look::parse("panel {\n  theme = light\n}\ntheme {\n  accent = #3584e4\n}\n");
/// assert!(look.light);
/// assert_eq!(look.theme.accent, stilra_ui::Rgba::opaque(0x35, 0x84, 0xe4));
/// assert_eq!(look.font, stilra_ui::look::DEFAULT_FONT);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub theme: Theme,
    pub light: bool,
    pub font: String,
    pub mono: String,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::base(false),
            light: false,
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
        Self::parse(&fs::read_to_string(path).unwrap_or_else(|_| DEFAULT_THEME.to_owned()))
    }

    pub fn parse(source: &str) -> Self {
        Self::parse_with_base(source, None)
    }

    /// Override the panel's light or dark base before applying theme tokens.
    pub fn parse_with_base(source: &str, light: Option<bool>) -> Self {
        let mut look = Self::default();
        let mut blocks = Vec::new();
        let mut tokens = Vec::new();

        for (index, line) in source.lines().enumerate() {
            let in_theme = blocks == ["theme"];

            let code = if in_theme {
                uncomment_color_value(line)
            } else {
                uncomment(line)
            };
            let text = code.trim();

            if let Some(header) = block_header(text) {
                if !text.ends_with('}') {
                    blocks.push(header.trim());
                }

                continue;
            }

            if text == "}" {
                blocks.pop();
                continue;
            }

            let Some((key, value)) = text.split_once('=') else {
                continue;
            };

            let (key, value) = (key.trim(), value.trim());

            if in_theme {
                if let Some(color) = Color::parse(value, Alpha::Optional) {
                    tokens.push(Token {
                        key,
                        rgba: color.as_rgba(),
                        line: index + 1,
                    });
                }
            } else if blocks == ["panel"] {
                look.panel_setting(key, value);
            }
        }

        if let Some(light) = light {
            look.light = light;
            look.theme = Theme::base(light);
        }

        look.theme.apply(&tokens);

        look
    }

    fn panel_setting(&mut self, key: &str, value: &str) {
        match (key, value) {
            ("theme", "dark" | "light") => {
                self.light = value == "light";
                self.theme = Theme::base(self.light);
            }
            ("font", font) if !font.is_empty() => self.font = font.into(),
            ("mono", mono) if !mono.is_empty() => self.mono = mono.into(),
            _ => {}
        }
    }
}
