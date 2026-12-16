//! TIFF and SVG sources become thumbnails through `Tile::decode`.

#[cfg(feature = "svg")]
use stilra_image::thumbnail::Tile;

#[cfg(feature = "svg")]
const LIMIT: usize = 1 << 20;

#[cfg(feature = "svg")]
#[test]
fn text_that_is_not_svg_is_rejected() {
    assert!(Tile::decode(b"<html><body>hello</body></html>", (4, 4), LIMIT).is_err());
    assert!(Tile::decode(b"<svg", (4, 4), LIMIT).is_err());
    assert!(Tile::decode(b"<svg xmlns='x'><rect", (4, 4), LIMIT).is_err());
}
