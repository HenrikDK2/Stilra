//! SVG color values.

/// Straight-alpha 8-bit color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: u8,
}

impl Rgba {
    pub const BLACK: Self = Self::opaque(0, 0, 0);

    pub const fn opaque(red: u8, green: u8, blue: u8) -> Self {
        Self {
            red,
            green,
            blue,
            alpha: 255,
        }
    }

    /// Premultiplied ARGB with `opacity` (0 to 1) multiplied into the alpha.
    pub fn premultiplied(self, opacity: f32) -> u32 {
        let alpha = (f32::from(self.alpha) * opacity.clamp(0., 1.)).round() as u32;
        let channel = |value: u8| (u32::from(value) * alpha + 127) / 255;

        alpha << 24 | channel(self.red) << 16 | channel(self.green) << 8 | channel(self.blue)
    }
}

/// Parses `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()` and common color names.
pub fn parse(text: &str) -> Option<Rgba> {
    let text = text.trim();

    if let Some(hex) = text.strip_prefix('#') {
        return hex_color(hex);
    }

    if let Some(arguments) = function_arguments(text) {
        return function_color(arguments);
    }

    named(&text.to_ascii_lowercase())
}

fn hex_color(hex: &str) -> Option<Rgba> {
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }

    let value = u32::from_str_radix(hex, 16).ok()?;
    let expand = |nibble: u32| (nibble * 17) as u8;

    match hex.len() {
        3 => Some(Rgba::opaque(
            expand(value >> 8 & 15),
            expand(value >> 4 & 15),
            expand(value & 15),
        )),
        6 => Some(Rgba::opaque(
            (value >> 16) as u8,
            (value >> 8) as u8,
            value as u8,
        )),
        8 => Some(Rgba {
            red: (value >> 24) as u8,
            green: (value >> 16) as u8,
            blue: (value >> 8) as u8,
            alpha: value as u8,
        }),
        _ => None,
    }
}

fn function_arguments(text: &str) -> Option<&str> {
    let body = text
        .strip_prefix("rgba(")
        .or_else(|| text.strip_prefix("rgb("))?;

    body.strip_suffix(')')
}

fn function_color(arguments: &str) -> Option<Rgba> {
    let parts: Vec<&str> = arguments
        .split([',', ' ', '/'])
        .filter(|part| !part.is_empty())
        .collect();

    if parts.len() != 3 && parts.len() != 4 {
        return None;
    }

    let channel = |part: &str| -> Option<u8> {
        match part.strip_suffix('%') {
            Some(percent) => Some(
                (percent.parse::<f32>().ok()? * 2.55)
                    .round()
                    .clamp(0., 255.) as u8,
            ),
            None => Some(part.parse::<f32>().ok()?.round().clamp(0., 255.) as u8),
        }
    };

    let alpha = match parts.get(3) {
        Some(part) => (part.parse::<f32>().ok()? * 255.).round().clamp(0., 255.) as u8,
        None => 255,
    };

    Some(Rgba {
        red: channel(parts[0])?,
        green: channel(parts[1])?,
        blue: channel(parts[2])?,
        alpha,
    })
}

fn named(name: &str) -> Option<Rgba> {
    let (red, green, blue) = match name {
        "black" => (0, 0, 0),
        "white" => (255, 255, 255),
        "red" => (255, 0, 0),
        "green" => (0, 128, 0),
        "lime" => (0, 255, 0),
        "blue" => (0, 0, 255),
        "yellow" => (255, 255, 0),
        "cyan" | "aqua" => (0, 255, 255),
        "magenta" | "fuchsia" => (255, 0, 255),
        "gray" | "grey" => (128, 128, 128),
        "silver" => (192, 192, 192),
        "orange" => (255, 165, 0),
        "purple" => (128, 0, 128),
        "brown" => (165, 42, 42),
        "pink" => (255, 192, 203),
        "navy" => (0, 0, 128),
        "teal" => (0, 128, 128),
        "maroon" => (128, 0, 0),
        "olive" => (128, 128, 0),
        "transparent" => {
            return Some(Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            });
        }
        _ => return None,
    };

    Some(Rgba::opaque(red, green, blue))
}
