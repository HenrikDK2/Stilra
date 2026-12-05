//! Color tokens shared by every Stilra surface: the `theme { }` config block.

use crate::Rgba;

/// Declares the token struct, its dark and light defaults and its config keys.
///
/// `palette! { accent = "accent", 0xf5a524ff, 0xe8930cff; }` expands to a
/// `Theme` struct with `pub accent: Rgba`, `Theme::base` picking the dark or light
/// value and `Theme::set` matching the key `"accent"`.
macro_rules! palette {
    ($( $(#[$doc:meta])* $field:ident = $key:literal, $dark:literal, $light:literal; )*) => {
        /// Theme colors, straight (not premultiplied) alpha as in the config
        /// file. Painting premultiplies.
        ///
        /// ```
        /// use stilra_ui::Rgba;
        /// use stilra_ui::Theme;
        ///
        /// let blue = Rgba::opaque(0x35, 0x84, 0xe4);
        /// let mut theme = Theme::base(false);
        /// assert!(theme.set("accent", blue));
        /// assert_eq!(theme.accent, blue);
        /// assert!(!theme.set("no-such-token", blue));
        /// ```
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct Theme {
            $($(#[$doc])* pub $field: Rgba,)*
        }

        impl Theme {
            /// Built-in dark (`light == false`) or light palette.
            pub fn base(light: bool) -> Self {
                Self {
                    $($field: Rgba::from_u32(if light { $light } else { $dark }),)*
                }
            }

            /// Sets the token named `key` (config spelling); `false` when unknown.
            pub fn set(&mut self, key: &str, rgba: Rgba) -> bool {
                match key {
                    $($key => self.$field = rgba,)*
                    _ => return false,
                }

                true
            }
        }
    };
}

palette! {
    accent = "accent", 0xf5a524ff, 0xe8930cff;
    /// Text and icons drawn on an accent fill.
    ink = "accent-ink", 0x1c1200ff, 0x1c1200ff;
    accent_text = "accent-text", 0xf7b54aff, 0x965000ff;
    /// Translucent accent for selected or open controls.
    soft = "accent-soft", 0xf5a52429, 0xe8930c2e;
    text1 = "text-1", 0xeceef2ff, 0x14161bff;
    text2 = "text-2", 0xb6bcc8ff, 0x424856ff;
    text3 = "text-3", 0x8e95a3ff, 0x5d6473ff;
    glass = "glass", 0x14161cc7, 0xfafafccc;
    popover = "popover", 0x14161ceb, 0xfcfcfdf0;
    card = "card", 0xffffff0e, 0xffffffa8;
    hover = "hover", 0xffffff17, 0x141e3214;
    separator = "separator", 0xffffff17, 0x141e321a;
    border = "border", 0xffffff1f, 0x141e321a;
    highlight = "highlight", 0xffffff14, 0xffffffb3;
    shadow = "shadow", 0x00000073, 0x1e283c2e;
    focus = "focus", 0xf7b54aff, 0x965000ff;
    empty = "ws-empty", 0xffffff09, 0x141e3209;
    occupied = "ws-occupied", 0xffffff1c, 0x141e321a;
    active = "ws-active", 0xf5a524ff, 0xe8930cff;
    off = "toggle-off", 0xffffff0e, 0x141e320f;
    track = "slider-track", 0xffffff24, 0x141e3221;
    badge = "badge", 0xf5a524ff, 0xe8930cff;
    danger = "danger", 0xff6b5eff, 0xff6b5eff;
    /// Fill of the LIVE chip while a screen is shared.
    rec = "rec", 0xf2555aff, 0xd23a40ff;
    /// Text on a `rec` fill.
    on_rec = "on-rec", 0xffffffff, 0xffffffff;
    success = "success", 0x4cc38aff, 0x4cc38aff;
}

/// One `key = #rrggbb[aa]` line of a `theme { }` block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token<'a> {
    pub key: &'a str,
    pub rgba: Rgba,
    /// 1-based config line, for diagnostics.
    pub line: usize,
}

impl Theme {
    /// Applies `theme { }` overrides in file order. `accent` also recolors
    /// `ws-active` unless the block sets `ws-active` itself. Returns the tokens
    /// whose key is unknown, for the caller to report.
    ///
    /// ```
    /// use stilra_ui::Rgba;
    /// use stilra_ui::{Theme, theme::Token};
    ///
    /// let blue = Rgba::opaque(0x35, 0x84, 0xe4);
    /// let mut theme = Theme::base(false);
    /// let tokens = [
    ///     Token { key: "accent", rgba: blue, line: 2 },
    ///     Token { key: "acent", rgba: blue, line: 3 },
    /// ];
    /// let unknown = theme.apply(&tokens);
    /// assert_eq!(theme.active, blue);
    /// assert_eq!(unknown, [tokens[1]]);
    /// ```
    pub fn apply<'a>(&mut self, tokens: &[Token<'a>]) -> Vec<Token<'a>> {
        let explicit_active = tokens.iter().any(|token| token.key == "ws-active");
        let mut unknown = Vec::new();

        for token in tokens {
            if token.key == "accent" && !explicit_active {
                self.active = token.rgba;
            }

            if !self.set(token.key, token.rgba) {
                unknown.push(*token);
            }
        }

        unknown
    }
}
