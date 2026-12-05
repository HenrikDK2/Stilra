//! SVG color values.

pub use stilra_color::Rgba;

/// Parses `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()` and common color names.
pub fn parse(text: &str) -> Option<Rgba> {
    let text = text.trim();

    if text.starts_with('#') {
        return Rgba::parse_hex(text);
    }

    if let Some(arguments) = function_arguments(text) {
        return function_color(arguments);
    }

    named(&text.to_ascii_lowercase())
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

    Some(Rgba::new(
        channel(parts[0])?,
        channel(parts[1])?,
        channel(parts[2])?,
        alpha,
    ))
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
        "transparent" => return Some(Rgba::TRANSPARENT),
        _ => return None,
    };

    Some(Rgba::opaque(red, green, blue))
}
