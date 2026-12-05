//! Picker and region overlay colors: the panel's `theme { }` tokens, read from
//! the same config file.
use std::{env, fs, path::PathBuf};

// Token values use straight RGBA in config order. Premultiply when painting.
macro_rules! palette {
    ($( $field:ident = $key:literal, $dark:literal, $light:literal; )*) => {
        #[derive(Clone, PartialEq)]
        pub struct Theme {
            $(pub $field: u32,)*
        }

        impl Theme {
            pub fn base(light: bool) -> Self {
                Self {
                    $($field: if light { $light } else { $dark },)*
                }
            }

            fn set(&mut self, key: &str, value: u32) -> bool {
                match key {
                    $($key => self.$field = value,)*
                    _ => return false,
                }

                true
            }
        }
    };
}

palette! {
    accent = "accent", 0xf5a524ff, 0xe8930cff;
    ink = "accent-ink", 0x1c1200ff, 0x1c1200ff;
    accent_text = "accent-text", 0xf7b54aff, 0x965000ff;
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
    shadow = "shadow", 0x00000073, 0x1e283c2e;
    focus = "focus", 0xf7b54aff, 0x965000ff;
    off = "toggle-off", 0xffffff0e, 0x141e320f;
    danger = "danger", 0xff6b5eff, 0xff6b5eff;
}

/// Colors, font families and the scrim strength that follows the theme.
#[derive(Clone)]
pub struct Look {
    pub theme: Theme,
    pub light: bool,
    pub font: String,
    pub mono: String,
}

impl Look {
    /// Region scrim alpha outside the rectangle: 55% dark, 48% light.
    pub fn region_scrim(&self) -> u32 {
        if self.light { 122 } else { 140 }
    }

    pub fn load() -> Self {
        let path = env::var_os("XDG_CONFIG_HOME")
            .filter(|path| !path.is_empty())
            .map(|path| PathBuf::from(path).join("wm/config"));
        let source = path
            .and_then(|path| fs::read_to_string(path).ok())
            .unwrap_or_default();

        Self::parse(&source)
    }

    fn parse(source: &str) -> Self {
        let mut look = Self {
            theme: Theme::base(false),
            light: false,
            font: "Noto Sans".into(),
            mono: "Noto Sans Mono".into(),
        };

        let mut blocks = Vec::new();
        let mut overrides = Vec::new();

        for line in source.lines() {
            let trimmed = line.split('#').next().unwrap_or("").trim();

            if let Some(name) = trimmed.strip_suffix('{') {
                blocks.push(name.trim());
                continue;
            }

            if trimmed == "}" {
                blocks.pop();
                continue;
            }

            let Some((key, value)) = trimmed.split_once('=') else {
                continue;
            };

            let (key, value) = (key.trim(), value.trim());

            match (blocks.as_slice(), key) {
                (["theme"], _) => overrides.extend(color(line).map(|color| (key, color))),
                (["panel"], "theme") if matches!(value, "dark" | "light") => {
                    look.light = value == "light";
                    look.theme = Theme::base(look.light);
                }
                (["panel"], "font") if !value.is_empty() => look.font = value.into(),
                (["panel"], "mono") if !value.is_empty() => look.mono = value.into(),
                _ => {}
            }
        }

        for (key, value) in overrides {
            look.theme.set(key, value);
        }

        look
    }
}

/// `key = #rrggbb[aa]` to straight RGBA; `None` for anything else.
fn color(line: &str) -> Option<u32> {
    let value = line.split_once('=')?.1.trim_start().strip_prefix('#')?;
    let digits = value.split('#').next()?.trim_end();

    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }

    let number = u32::from_str_radix(digits, 16).ok()?;

    match digits.len() {
        6 => Some(number << 8 | 255),
        8 => Some(number),
        _ => None,
    }
}
