//! Raw 8-bit samples to straight-alpha ARGB.

use super::ifd::{Alpha, Color, Plan};

/// Converts one row of interleaved samples into `row.len()` pixels.
pub fn convert_row(plan: &Plan, samples: &[u8], row: &mut [u32]) {
    let step = plan.samples;

    for (pixel, sample) in row.iter_mut().zip(samples.chunks_exact(step)) {
        let [gray_or_red, green, blue, extra] = match (plan.color, step) {
            (Color::Rgb, 3) => [sample[0], sample[1], sample[2], 255],
            (Color::Rgb, _) => [sample[0], sample[1], sample[2], sample[3]],
            (Color::Palette, _) => {
                *pixel = plan.palette[usize::from(sample[0])];
                continue;
            }
            (_, 1) => [sample[0]; 4],
            _ => [sample[0], sample[0], sample[0], sample[1]],
        };

        let level = |value: u8| match plan.color {
            Color::WhiteIsZero => 255 - value,
            _ => value,
        };

        let alpha = match (plan.alpha, plan.color) {
            (Alpha::None, _) => 255,
            (_, Color::Rgb) => extra,
            _ => sample[1],
        };

        let [red, green, blue] = if plan.color == Color::Rgb {
            [gray_or_red, green, blue]
        } else {
            [gray_or_red; 3]
        }
        .map(|value| straight(level(value), alpha, plan.alpha));

        *pixel = u32::from_be_bytes([alpha, red, green, blue]);
    }
}

/// Undoes associated alpha so every decoder hands back straight alpha.
fn straight(value: u8, alpha: u8, kind: Alpha) -> u8 {
    if kind == Alpha::Premultiplied && alpha != 0 {
        (u32::from(value) * 255 / u32::from(alpha)).min(255) as u8
    } else {
        value
    }
}
