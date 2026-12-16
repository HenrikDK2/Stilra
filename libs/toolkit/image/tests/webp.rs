use stilra_image::thumbnail::Tile;

struct Reference {
    size: (usize, usize),
    webp: &'static [u8],
    rgba: &'static [u8],
}

// Synthetic gradients and a three-color pattern, encoded with cwebp 1.6.0.
// The corresponding .rgba files are the straight decoded pixels from dwebp.
const REFERENCES: &[Reference] = &[Reference {
    size: (11, 7),
    webp: include_bytes!("images/webp-palette.webp"),
    rgba: include_bytes!("images/webp-palette.rgba"),
}];

#[test]
fn webp_thumbnail_checks_limit_and_premultiplies() {
    let reference = &REFERENCES[0];
    let (width, height) = reference.size;
    let count = width * height;
    assert!(Tile::decode(reference.webp, reference.size, count - 1).is_err());
    let tile = Tile::decode(reference.webp, reference.size, count).unwrap();
    assert_eq!(tile.source_pixels(), count);

    for (&pixel, rgba) in tile.pixels.iter().zip(reference.rgba.as_chunks::<4>().0) {
        let alpha = rgba[3];
        let scale = |channel: u8| ((u32::from(channel) * u32::from(alpha) + 127) / 255) as u8;
        assert_eq!(
            pixel.to_be_bytes(),
            [alpha, scale(rgba[0]), scale(rgba[1]), scale(rgba[2])]
        );
    }
}
