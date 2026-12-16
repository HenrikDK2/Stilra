use super::{over, over_pixel};

fn random(seed: &mut u32) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed
}

#[test]
fn scalar_blend_rounds_each_channel() {
    for (color, coverage) in [(0xff00_0000, 255), (0x8040_2010, 128), (0xffff_ffff, 1)] {
        for pixel in [0, 0xffff_ffff, 0x1234_5678] {
            let mut expected = 0;
            let scale = |value: u32, factor: u32| (value * factor + 127) / 255;
            let inverse = 255 - scale(color >> 24, coverage);
            for shift in [0, 8, 16, 24] {
                let channel = scale((color >> shift) & 255, coverage)
                    + scale((pixel >> shift) & 255, inverse);
                expected |= channel.min(255) << shift;
            }
            assert_eq!(over_pixel(pixel, color, coverage as u8), expected);
        }
    }
}

#[test]
fn rows_match_the_scalar_blend() {
    let mut seed = 0x2545_f491_u32;
    let row: Vec<u32> = (0..1031).map(|_| random(&mut seed)).collect();
    let mut coverage: Vec<u8> = (0..=255).collect();
    coverage.extend((0..1031 - 256).map(|_| random(&mut seed) as u8));

    for _ in 0..64 {
        // Also colours that are not premultiplied, whose sums saturate.
        let color = random(&mut seed);
        coverage.rotate_left(7);
        let mut blended = row.clone();
        over(&mut blended, color, &coverage);

        for (index, (&pixel, &out)) in row.iter().zip(&blended).enumerate() {
            assert_eq!(
                out,
                over_pixel(pixel, color, coverage[index]),
                "{color:x} at {index}"
            );
        }
    }
}
