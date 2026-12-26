use super::{fade, fade_copy, fade_pixel};

/// The rounding the fade promises, one channel at a time.
fn reference(pixel: u32, alpha: u8) -> u32 {
    u32::from_le_bytes(
        pixel
            .to_le_bytes()
            .map(|channel| ((u32::from(channel) * u32::from(alpha) + 127) / 255) as u8),
    )
}

#[test]
fn every_channel_value_rounds_like_division_at_every_alpha() {
    for alpha in 0..=255u8 {
        for value in 0..=255u32 {
            let pixel = value | (255 - value) << 8 | value << 16 | (value / 2) << 24;
            assert_eq!(fade_pixel(pixel, alpha), reference(pixel, alpha));
        }
    }
}

#[test]
fn vector_rows_match_the_pixel_fade() {
    let mut seed = 0x9e37_79b9_u32;
    let source: Vec<u32> = (0..1031)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        })
        .collect();

    for alpha in [0, 1, 2, 7, 45, 127, 128, 200, 254, 255] {
        let expected: Vec<u32> = source
            .iter()
            .map(|&pixel| reference(pixel, alpha))
            .collect();
        let mut copied = vec![0; source.len()];
        fade_copy(&mut copied, &source, alpha);
        let mut faded = source.clone();
        fade(&mut faded, alpha);

        assert_eq!(copied, expected, "copy at {alpha}");
        assert_eq!(faded, expected, "in place at {alpha}");
    }
}

#[test]
fn every_channel_and_alpha_match_integer_division() {
    for alpha in 0..=255u8 {
        let mut pixels = std::array::from_fn::<_, 256, _>(|i| u32::from_ne_bytes([i as u8; 4]));
        super::fade(&mut pixels, alpha);
        for (i, pixel) in pixels.into_iter().enumerate() {
            let expected = ((i * usize::from(alpha) + 127) / 255) as u8;
            assert_eq!(pixel.to_ne_bytes(), [expected; 4]);
        }
    }
}
