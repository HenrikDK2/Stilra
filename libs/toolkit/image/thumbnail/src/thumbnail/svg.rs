//! SVG thumbnails rendered by `stilra-svg` straight to the tile size.

use super::Tile;
use crate::Error;

/// How far into the file the `<svg` root element must start.
const SNIFF_LEN: usize = 4096;

/// Renders `bytes` if they look like an SVG document; `None` leaves other formats to the caller.
pub fn decode(bytes: &[u8], size: (usize, usize), limit: usize) -> Option<Result<Tile, Error>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);

    if !text.trim_start().starts_with('<') || !has_root(text) {
        return None;
    }

    Some(render(text, size, limit))
}

fn has_root(text: &str) -> bool {
    let mut end = text.len().min(SNIFF_LEN);

    while !text.is_char_boundary(end) {
        end -= 1;
    }

    text[..end].contains("<svg")
}

fn render(text: &str, size: (usize, usize), limit: usize) -> Result<Tile, Error> {
    // A vector has no source pixel plane. Charge the raster we actually create and persist.
    let source_pixels = crate::dimensions(size.0, size.1)?;
    if source_pixels > limit {
        return Err("thumbnail source exceeds pixel limit");
    }

    let width = u32::try_from(size.0).map_err(|_| "unsupported output size")?;
    let height = u32::try_from(size.1).map_err(|_| "unsupported output size")?;
    let pixmap = stilra_svg::render(text, width, height)?;

    Ok(Tile {
        size,
        pixels: pixmap.pixels.into_boxed_slice(),
        source_pixels,
    })
}

#[test]
fn vector_budget_matches_cached_raster_cost() {
    let bytes = br#"<svg viewBox="0 0 1000 1000"><rect width="1000" height="1000"/></svg>"#;
    for decode in [Tile::decode, Tile::decode_icon] {
        let tile = decode(bytes, (4, 4), 16).unwrap();
        assert_eq!(tile.source_pixels(), 16);
        assert_eq!(
            decode(bytes, (4, 4), 15).err(),
            Some("thumbnail source exceeds pixel limit")
        );
    }
}

#[cfg(all(test, feature = "thumbnail-cache"))]
#[test]
fn warm_vector_cost_enforces_the_same_caller_limit() {
    use super::{DiskCache, Key};
    use stilra_os::file_tree::Stage;
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".vector-cost-").unwrap();
    let path = stage.path().join("icon.svg");
    let bytes = br#"<svg viewBox="0 0 1 1"><rect width="1" height="1"/></svg>"#;
    std::fs::write(&path, bytes).unwrap();

    let key = Key::new(&path.metadata().unwrap(), (4, 4));
    let mut cache = DiskCache::open(stage.path().join("cache")).unwrap();
    let tile = Tile::decode(bytes, (4, 4), 16).unwrap();
    cache.insert(key, &tile, 4096).unwrap();
    let warm = cache.get(key, (4, 4)).unwrap();
    assert_eq!(warm.pixels, tile.pixels);
    for limit in [15, 16] {
        assert_eq!(
            warm.source_pixels() <= limit,
            Tile::decode(bytes, (4, 4), limit).is_ok()
        );
    }
}
