use super::{over, over_pixel};

/// Each channel the rounded division the blend promises.
fn reference(pixel: u32, color: u32, inverse: u8) -> u32 {
    let (pixel, color) = (pixel.to_le_bytes(), color.to_le_bytes());
    u32::from_le_bytes(std::array::from_fn(|i| {
        let under = (u32::from(pixel[i]) * u32::from(inverse) + 127) / 255;
        (u32::from(color[i]) + under) as u8
    }))
}

#[test]
fn rows_match_the_rounded_blend_for_every_alpha() {
    let mut seed = 0x2545_f491_u32;
    let row: Vec<u32> = (0..1029)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        })
        .collect();

    for alpha in 1..=255u32 {
        let inverse = (255 - alpha) as u8;
        let channel = |c: u32| c * alpha / 255;
        let color = alpha << 24 | channel(200) << 16 | channel(90) << 8 | channel(255);
        let mut blended = row.clone();
        over(&mut blended, color, inverse);

        for (index, (&pixel, &out)) in row.iter().zip(&blended).enumerate() {
            assert_eq!(
                out,
                reference(pixel, color, inverse),
                "alpha {alpha} at {index}"
            );
            assert_eq!(over_pixel(pixel, color, inverse), out);
        }
    }
}
