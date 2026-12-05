//! TIFF and SVG sources become thumbnails through `Tile::decode`.

mod tiff_fixture;

use stilra_image::thumbnail::Tile;
use tiff_fixture::{Compression, Spec, build, samples};

const LIMIT: usize = 1 << 20;

#[test]
fn tiff_thumbnail_averages_source_pixels() {
    let flat = vec![200; 5 * 3 * 3];

    for compression in [
        Compression::None,
        Compression::PackBits,
        Compression::Lzw,
        Compression::Deflate,
    ] {
        let spec = Spec {
            compression,
            ..Spec::default()
        };

        let tile = Tile::decode(&build(&spec, &flat), (5, 3), LIMIT).unwrap();

        assert!(tile.pixels.iter().all(|&pixel| pixel == 0xffc8_c8c8));
        assert_eq!(tile.source_pixels(), 15);
    }

    let varied = build(&Spec::default(), &samples(3));
    assert!(Tile::decode(&varied, (5, 3), 10).is_err());
}

#[cfg(feature = "svg")]
#[test]
fn svg_thumbnail_is_rendered_at_tile_size_with_transparent_margins() {
    let source = br##"<?xml version="1.0"?>
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 5">
            <rect width="10" height="5" fill="#ff0000"/>
        </svg>"##;

    let tile = Tile::decode(source, (10, 10), LIMIT).unwrap();

    assert_eq!(tile.size, (10, 10));
    assert_eq!(tile.pixels[5 * 10 + 5], 0xffff_0000);
    assert_eq!(tile.pixels[0], 0);
}

#[cfg(feature = "svg")]
#[test]
fn text_that_is_not_svg_is_rejected() {
    assert!(Tile::decode(b"<html><body>hello</body></html>", (4, 4), LIMIT).is_err());
    assert!(Tile::decode(b"<svg", (4, 4), LIMIT).is_err());
    assert!(Tile::decode(b"<svg xmlns='x'><rect", (4, 4), LIMIT).is_err());
}
