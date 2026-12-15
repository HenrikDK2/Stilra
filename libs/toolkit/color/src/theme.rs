//! Color tokens shared by every Stilra surface: the `theme { }` palette.

use crate::Rgba;

/// Declares the token fields, defaults and config keys.
macro_rules! palette {
    ($( $(#[$doc:meta])* $field:ident = $key:literal, $default:literal; )*) => {
        /// Theme colors, straight (not premultiplied) alpha as in the config
        /// file. Painting premultiplies.
        ///
        /// ```text
        /// use stilra_color::Rgba;
        /// use stilra_color::Theme;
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
            /// An explicit glass setting also controls application windows.
            pub glass_configured: bool,
            $($(#[$doc])* pub $field: Rgba,)*
        }

        impl Default for Theme {
            fn default() -> Self {
                Self {
                    frost: true,
                    glass_configured: false,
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

                if key == "glass" {
                    self.glass_configured = true;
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

    /// Muted text for confirmed positive status. Offline and unknown use neutral ink.
    pub fn positive(&self) -> Rgba {
        if self.prefers_dark() {
            Rgba::from_u32(0x85cda3ff)
        } else {
            Rgba::from_u32(0x185d3dff)
        }
    }

    /// Error labels on neutral surfaces use the danger hue with stronger text contrast.
    pub fn error_text(&self) -> Rgba {
        self.danger.lerp(self.text1, 0.35)
    }

    /// Use the palette's surface color with 7% backdrop transmission unless
    /// the user supplied a glass color, including one equal to the panel default.
    pub fn window_glass(&self) -> Rgba {
        if self.glass_configured {
            self.glass
        } else {
            Rgba {
                alpha: 237,
                ..self.popover
            }
        }
    }

    /// Panel cards use the denser popover tint unless the user customized panel glass.
    pub fn panel_popover(&self) -> Rgba {
        if self.glass_configured {
            self.glass
        } else {
            self.popover
        }
    }

    /// Distinguish detail cards without letting translucent text weaken the backdrop.
    pub fn panel_detail(&self) -> Rgba {
        let base = self.panel_popover();
        let mut tint = base.lerp(self.text2, 0.13);
        tint.alpha = tint.alpha.max(base.alpha);
        tint
    }

    /// Whether the main panel surface is darker than middle gray.
    pub fn prefers_dark(&self) -> bool {
        let Rgba {
            red, green, blue, ..
        } = self.popover;
        // Rec. 709 weights on encoded sRGB components.
        2126 * u32::from(red) + 7152 * u32::from(green) + 722 * u32::from(blue) < 128 * 10_000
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

            let Some(color) = Rgba::parse_hex_full(value) else {
                invalid(key, value);
                continue;
            };

            let rgba = color;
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

#[test]
fn window_tint_follows_explicit_glass_even_when_it_matches_the_panel_default() {
    for value in [
        "@default",
        "#14161cc7",
        "#14161ce6",
        "#22446680",
        "#123456ff",
    ] {
        let mut theme = Theme::default();
        theme.apply([("glass", value)], |_, _| panic!("invalid glass {value}"));
        if value == "@default" {
            assert_eq!(theme.window_glass(), Rgba::from_u32(0x14161ced));
            assert_eq!(theme.glass, Rgba::from_u32(0x14161cc7));
        } else {
            assert_eq!(theme.window_glass(), Rgba::parse_hex_full(value).unwrap());
            assert_eq!(theme.window_glass(), theme.glass);
        }
        assert_eq!(theme.tile_preview, theme.glass);
        assert_eq!(theme.popover, Rgba::from_u32(0x14161ceb));
    }
}

#[test]
fn window_tint_tracks_light_surfaces_until_glass_is_configured() {
    let mut theme = Theme::default();
    let invalid = |_: &str, _: &str| panic!("invalid theme setting");
    theme.apply([("popover", "#f0eeeaff")], invalid);
    assert_eq!(theme.window_glass(), Rgba::from_u32(0xf0eeeaed));
    theme.apply([("glass", "#14161cc7"), ("popover", "#ccddeeff")], invalid);
    assert_eq!(theme.window_glass(), Rgba::from_u32(0x14161cc7));
    theme.apply([("popover", "#ffffffff")], invalid);
    assert_eq!(theme.window_glass(), Rgba::from_u32(0x14161cc7));
}

#[test]
fn panel_cards_use_popover_tint_without_changing_the_rail() {
    let mut theme = Theme::default();
    assert_eq!(theme.panel_popover(), theme.popover);
    assert!(theme.window_glass().alpha > theme.panel_popover().alpha);
    assert!(theme.panel_popover().alpha > theme.glass.alpha);
    let rail = theme.glass;
    theme.set("popover", Rgba::from_u32(0x456789f8));
    assert_eq!(theme.panel_popover(), theme.popover);
    assert_eq!(theme.glass, rail);
    theme.set("glass", rail);
    assert_eq!(theme.panel_popover(), rail);
}

#[test]
fn translucent_secondary_text_keeps_opaque_panel_cards_solid() {
    for key in ["popover", "glass"] {
        let mut theme = Theme::default();
        theme.apply([(key, "#14161cff"), ("text-2", "#ffffff80")], |_, _| {
            panic!("invalid theme setting");
        });
        let card = theme.panel_detail();
        assert_eq!(card.alpha, 255);
        assert!(card.red > theme.panel_popover().red);
    }
}
