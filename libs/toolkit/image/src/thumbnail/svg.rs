//! SVG thumbnails rendered by `stilra-svg` straight to the tile size.

use super::Tile;
use crate::Error;

/// How far into the file the `<svg` root element must start.
const SNIFF_LEN: usize = 4096;

/// Renders `bytes` if they look like an SVG document; `None` leaves other formats to the caller.
pub fn decode(bytes: &[u8], size: (usize, usize)) -> Option<Result<Tile, Error>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);

    if !text.trim_start().starts_with('<') || !has_root(text) {
        return None;
    }

    Some(render(text, size))
}

fn has_root(text: &str) -> bool {
    let mut end = text.len().min(SNIFF_LEN);

    while !text.is_char_boundary(end) {
        end -= 1;
    }

    text[..end].contains("<svg")
}

fn render(text: &str, size: (usize, usize)) -> Result<Tile, Error> {
    crate::dimensions(size.0, size.1)?;

    let width = u32::try_from(size.0).map_err(|_| "unsupported output size")?;
    let height = u32::try_from(size.1).map_err(|_| "unsupported output size")?;
    let pixmap = stilra_svg::render(text, width, height)?;

    Ok(Tile {
        size,
        pixels: pixmap.pixels.into_boxed_slice(),
        source_pixels: size.0 * size.1,
    })
}
