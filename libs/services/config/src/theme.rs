//! Color tokens shared by every Stilra surface: the `theme { }` config block.

use crate::{Alpha, Color, block_settings};
use stilra_color::Rgba;

/// Declares the token fields, defaults and config keys.
macro_rules! palette {
    ($( $(#[$doc:meta])* $field:ident = $key:literal, $default:literal; )*) => {
        /// Theme colors, straight (not premultiplied) alpha as in the config
        /// file. Painting premultiplies.
        ///
        /// ```text
        /// use stilra_color::Rgba;
        /// use stilra_config::Theme;
        ///
        /// let blue = Rgba::opaque(0x35, 0x84, 0xe4);
        /// let mut theme = Theme::default();
        /// assert!(theme.set("accent", blue));
        /// assert_eq!(theme.accent, blue);
        /// assert!(!theme.set("no-such-token", blue));
        /// ```
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct Theme {
            /// Whether shell glass uses backdrop blur.
            pub frost: bool,
            $($(#[$doc])* pub $field: Rgba,)*
        }

        impl Default for Theme {
            fn default() -> Self {
                Self {
                    frost: true,
                    $($field: Rgba::from_u32($default),)*
                }
            }
        }

        impl Theme {
            /// Names accepted in a `theme` block.
            pub const KEYS: &[&str] = &["frost", $($key,)*];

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
    accent = "accent", 0xf5a524ff;
    /// Text and icons drawn on an accent fill.
    ink = "accent-ink", 0x1c1200ff;
    accent_text = "accent-text", 0xf7b54aff;
    /// Translucent accent for selected or open controls.
    soft = "accent-soft", 0xf5a52429;
    text1 = "text-1", 0xeceef2ff;
    text2 = "text-2", 0xb6bcc8ff;
    text3 = "text-3", 0x8e95a3ff;
    glass = "glass", 0x14161cc7;
    /// Fill of the Shift-drag tile drop zone; follows `glass` unless set.
    tile_preview = "tile-preview", 0x14161cc7;
    popover = "popover", 0x14161ceb;
    card = "card", 0xffffff0e;
    hover = "hover", 0xffffff17;
    separator = "separator", 0xffffff17;
    border = "border", 0xffffff1f;
    highlight = "highlight", 0xffffff14;
    shadow = "shadow", 0x00000073;
    focus = "focus", 0xf7b54aff;
    empty = "ws-empty", 0xffffff09;
    occupied = "ws-occupied", 0xffffff1c;
    active = "ws-active", 0xf5a524ff;
    off = "toggle-off", 0xffffff0e;
    track = "slider-track", 0xffffff24;
    badge = "badge", 0xf5a524ff;
    danger = "danger", 0xff6b5eff;
    /// Fill of the LIVE chip while a screen is shared.
    rec = "rec", 0xf2555aff;
    /// Text on a `rec` fill.
    on_rec = "on-rec", 0xffffffff;
    success = "success", 0x4cc38aff;
    outline_active = "outline-active", 0xf5a524ff;
    outline_inactive = "outline-inactive", 0x363e44ff;
    banner_text = "banner-text", 0xf0ede7ff;
    banner_muted = "banner-muted", 0xaaaeb1ff;
    banner_accent = "banner-accent", 0xffbf5aff;
    banner_background = "banner-background", 0x1e2128ff;
    lock_background = "lock-background", 0x14161cff;
    greeter_background = "greeter-background", 0x161922ff;
    lock_scrim = "lock-scrim", 0x00000060;
    overlay_scrim = "overlay-scrim", 0x00000066;
    region_scrim = "region-scrim", 0x0000008c;
    region_guides = "region-guides", 0xffffff55;
    loupe_outer = "loupe-outer", 0x000000ff;
    loupe_inner = "loupe-inner", 0xffffffff;
    share_separator = "share-separator", 0x181818ff;
    desktop_background = "desktop-background", 0x15181eff;
    bell_flash = "bell-flash", 0xffffff30;
}

impl Theme {
    /// Default logical side of an artwork icon in a tile grid.
    pub const GRID_ICON_SIZE: i32 = 64;

    /// Loads appearance from an explicit config or the standard Stilra config.
    ///
    /// ```
    /// let theme = stilra_config::Theme::load(None);
    /// let dark = theme.prefers_dark();
    /// ```
    pub fn load(path: Option<&std::path::Path>) -> Self {
        let path = path
            .map(std::path::Path::to_path_buf)
            .or_else(crate::default_path);

        match path.and_then(|path| crate::read_to_string(&path).ok()) {
            Some(source) => Self::parse(&source, "stilra"),
            None => Self::default(),
        }
    }

    /// Whether the main panel surface is darker than middle gray.
    pub fn prefers_dark(&self) -> bool {
        let Rgba {
            red, green, blue, ..
        } = self.popover;
        // Rec. 709 weights on encoded sRGB components.
        2126 * u32::from(red) + 7152 * u32::from(green) + 722 * u32::from(blue) < 128 * 10_000
    }

    /// Reads only the appearance tokens from the system config for the login screen.
    pub fn for_greeter() -> Self {
        let path = "/etc/stilra/config";
        stilra_log::info!("config", path = path, "greeter theme configuration");

        match std::fs::read_to_string(path) {
            Ok(source) => Self::parse(&source, "greeter"),
            Err(_) => Self::default(),
        }
    }

    /// Reads the tokens in the shared config, reporting unknown keys and invalid colors.
    ///
    /// ```text
    /// let theme = stilra_config::Theme::parse("theme {\n accent = #3584e4\n}\n", "example");
    /// assert_eq!(theme.accent, theme.active);
    ///
    /// // The tile drop zone defaults to the panel glass, follows a glass override,
    /// // and takes its own override.
    /// let theme = stilra_config::Theme::default();
    /// assert_eq!(theme.tile_preview, theme.glass);
    /// let theme = stilra_config::Theme::parse("theme {\n glass = #102030c0\n}\n", "example");
    /// assert_eq!(theme.tile_preview, theme.glass);
    /// let source = "theme {\n tile-preview = #11223344\n}\n";
    /// let theme = stilra_config::Theme::parse(source, "example");
    /// assert_eq!(theme.tile_preview.alpha, 0x44);
    /// assert_ne!(theme.tile_preview, theme.glass);
    /// ```
    pub fn parse(source: &str, component: &str) -> Self {
        let mut theme = Self::default();
        theme.apply(block_settings(source, "theme"), |key, value| {
            stilra_log::warn!(
                "config",
                "{component}: invalid setting {key} = {value} in theme"
            );
        });

        theme
    }

    /// Applies settings in order. An explicit workspace color takes precedence over accent.
    pub fn apply<'a>(
        &mut self,
        settings: impl IntoIterator<Item = (&'a str, &'a str)>,
        mut invalid: impl FnMut(&str, &str),
    ) {
        let mut active = None;
        let mut accent = None;
        let mut outline = None;
        let mut preview = None;

        for (key, value) in settings {
            if key == "frost" {
                match value {
                    "on" | "@default" => self.frost = true,
                    "off" => self.frost = false,
                    _ => invalid(key, value),
                }

                continue;
            }

            if !Self::KEYS.contains(&key) {
                invalid(key, value);
                continue;
            }

            if value == "@default" {
                continue;
            }

            let Some(color) = Color::parse(value, Alpha::Optional) else {
                invalid(key, value);
                continue;
            };

            let rgba = color.as_rgba();
            self.set(key, rgba);

            match key {
                "ws-active" => active = Some(rgba),
                "accent" => accent = Some(rgba),
                "outline-active" => outline = Some(rgba),
                "tile-preview" => preview = Some(rgba),
                _ => {}
            }
        }

        // The tile drop zone matches the panel glass unless set explicitly.
        self.tile_preview = preview.unwrap_or(self.glass);

        if let Some(color) = active.or(accent) {
            self.active = color;
        }

        // The focused window outline follows the accent unless set explicitly.
        if let Some(color) = outline.or(accent) {
            self.outline_active = color;
        }
    }
}
