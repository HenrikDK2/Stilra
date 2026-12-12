//! Static blue-noise dither shared by the CPU row converters and the GPU
//! encode pass (`libs/platform/sys-vulkan/shaders/blue.glsl` embeds the same table).
//!
//! A code is `floor(signal + threshold)`: the threshold is `(rank + 0.5) / 256`,
//! so the result stays within one code of plain rounding (±0.5 LSB of noise)
//! and the average over a few pixels reproduces the fraction. The pattern depends
//! on the output pixel position only, never on time, so identical input gives
//! identical frames.

/// Tile edge in pixels; the tile repeats over the output.
pub const TILE: usize = 16;

/// Thresholds of one 16-pixel phase window, duplicated so any eight-lane load
/// from `start & 15` stays inside the array.
pub type Window = [f32; 2 * TILE];

/// Void-and-cluster ranks 0..=255 of a 16×16 torus (Gaussian sigma 1.5, seed 7),
/// row-major with y rows.
pub const BLUE_NOISE: [u8; TILE * TILE] = [
    2, 86, 141, 232, 30, 122, 178, 134, 64, 1, 90, 128, 21, 72, 98, 42, //
    243, 185, 20, 66, 188, 81, 244, 99, 218, 145, 195, 50, 181, 226, 194, 153, //
    60, 127, 203, 97, 222, 138, 38, 18, 167, 110, 32, 239, 107, 10, 120, 82, //
    214, 166, 46, 117, 7, 171, 202, 77, 254, 58, 207, 150, 65, 163, 251, 29, //
    104, 12, 247, 156, 236, 56, 106, 154, 189, 130, 9, 84, 220, 36, 135, 182, //
    225, 143, 68, 85, 34, 125, 221, 15, 45, 94, 227, 175, 114, 201, 80, 54, //
    23, 190, 129, 210, 177, 197, 70, 142, 234, 165, 27, 137, 51, 3, 238, 160, //
    91, 44, 231, 0, 103, 25, 248, 87, 113, 206, 69, 249, 187, 101, 211, 123, //
    255, 169, 109, 62, 164, 149, 48, 180, 5, 41, 126, 83, 157, 33, 144, 67, //
    199, 31, 140, 213, 242, 74, 124, 224, 193, 147, 233, 13, 217, 59, 179, 11, //
    118, 79, 186, 14, 92, 196, 17, 95, 57, 168, 102, 200, 116, 246, 96, 223, //
    159, 245, 55, 132, 40, 229, 158, 133, 253, 26, 73, 47, 152, 24, 136, 43, //
    8, 93, 151, 219, 115, 174, 63, 35, 208, 119, 230, 176, 89, 191, 75, 204, //
    228, 183, 22, 192, 76, 4, 241, 88, 184, 16, 139, 215, 6, 240, 170, 108, //
    131, 71, 37, 252, 100, 148, 198, 111, 155, 78, 39, 105, 61, 121, 28, 52, //
    173, 212, 112, 162, 53, 216, 19, 49, 237, 205, 172, 250, 161, 209, 146, 235, //
];

/// Output depth the dither targets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Depth {
    /// Ten-bit codes; the normal HDR framebuffer.
    #[default]
    Ten,
    /// The link drops to 8 bpc: dither at the eight-bit step and write the
    /// ten-bit word whose top eight bits are that code.
    Eight,
}

/// Dither offset in `(0, 1)` at output pixel `(x, y)`.
pub fn threshold(x: usize, y: usize) -> f32 {
    (f32::from(BLUE_NOISE[(y % TILE) * TILE + x % TILE]) + 0.5) / 256.
}

/// Thresholds of row `y` for lanes starting at output column `x`.
pub fn window(x: usize, y: usize) -> Window {
    std::array::from_fn(|lane| threshold(x + lane, y))
}

/// Quantizes `signal` (ten-bit scale, 0..=1023) with `offset` and returns the
/// ten-bit code to store.
pub fn quantize(signal: f32, offset: f32, depth: Depth) -> u32 {
    match depth {
        Depth::Ten => ((signal + offset) as u32).min(1023),
        Depth::Eight => {
            let code = ((signal * (255. / 1023.) + offset) as u32).min(255);

            (code as f32 * (1023. / 255.)).round() as u32
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_are_a_permutation() {
        let mut seen = [false; TILE * TILE];

        for rank in BLUE_NOISE {
            assert!(!std::mem::replace(&mut seen[usize::from(rank)], true));
        }
    }

    #[test]
    fn small_windows_average_the_fraction() {
        // Any 4x4 window, any fraction: the share of lifted pixels is within 0.2.
        let mut worst = 0f32;

        for fraction in 1..16 {
            let fraction = fraction as f32 / 16.;

            for y in 0..TILE {
                for x in 0..TILE {
                    let lifted = (0..16)
                        .filter(|index| threshold(x + index % 4, y + index / 4) >= 1. - fraction)
                        .count();
                    worst = worst.max((lifted as f32 / 16. - fraction).abs());
                }
            }
        }

        assert!(worst < 0.2, "{worst}");
    }

    #[test]
    fn eight_bit_words_keep_their_top_byte() {
        for code in 0..=255u32 {
            let word = quantize(code as f32 * (1023. / 255.), 0.5, Depth::Eight);

            assert_eq!(word >> 2, code, "{word}");
        }
    }

    #[test]
    fn shader_table_matches() {
        let source = include_str!("../../../../platform/sys-vulkan/shaders/blue.glsl");
        let start = source.find("BLUE[64]").expect("table");
        let list = &source[start..];
        let list = &list[list.find('(').unwrap() + 1..list.find(')').unwrap()];
        let ranks: Vec<u8> = list
            .split(',')
            .flat_map(|word| {
                let digits = word.trim().trim_end_matches('u').trim_start_matches("0x");

                u32::from_str_radix(digits, 16).unwrap().to_le_bytes()
            })
            .collect();

        assert_eq!(ranks, BLUE_NOISE);
    }
}
