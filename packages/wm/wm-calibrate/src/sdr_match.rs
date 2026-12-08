//! "SDR match" screen: SDR content at the candidate white level, drawn the way the
//! compositor draws SDR windows on an HDR output, over a gray ramp and a test picture.
use crate::pattern::Canvas;
use stilra_color::{ColorDescription, Luminance, Options, Primaries, Transfer, Transform};

/// Gray ramp patches, from code 0 to code 255.
const RAMP_PATCHES: usize = 11;
/// Test picture size in cells.
const PICTURE_COLUMNS: usize = 96;
const PICTURE_ROWS: usize = 32;

/// SDR white in HDR mode at `white` nits, as 8-bit PQ pixels on a BT.2020 surface.
fn transform(white: f32) -> Transform {
    let mut source = ColorDescription::default();
    source.luminance.reference_white = white;
    source.luminance.max = white;
    let target = ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        luminance: Luminance {
            max: 10000.,
            ..source.luminance
        },
        ..source
    };

    Transform::new(&source, &target, Options::default())
}

/// XRGB8888 pixel of the sRGB-primaries, gamma 2.2 color `rgb`.
fn pixel(rgb: [f32; 3], transform: Option<&Transform>) -> u32 {
    let signal = transform.map_or(rgb, |transform| transform.pixel(rgb));
    let [red, green, blue] = signal.map(|value| (value.clamp(0., 1.) * 255.).round() as u32);

    red << 16 | green << 8 | blue
}

/// A landscape with sky, sun, hills, skin tones and neutrals, as relative sRGB.
fn picture(column: usize, row: usize) -> [f32; 3] {
    let x = column as f32 / (PICTURE_COLUMNS - 1) as f32;
    let y = row as f32 / (PICTURE_ROWS - 1) as f32;

    if y > 0.82 {
        // Neutral and skin-tone swatches.
        let swatches = [
            [0.96, 0.96, 0.96],
            [0.5, 0.5, 0.5],
            [0.18, 0.18, 0.18],
            [0.87, 0.67, 0.55],
            [0.55, 0.36, 0.28],
            [0.8, 0.2, 0.15],
        ];

        return swatches[((x * swatches.len() as f32) as usize).min(swatches.len() - 1)];
    }

    let ridge = 0.5 + 0.12 * (x * 9.).sin() + 0.06 * (x * 23.).sin();

    if y > ridge {
        let shade = 0.35 + 0.65 * (y - ridge) / (0.82 - ridge);

        return [0.1 * shade, 0.5 * shade, 0.12 * shade];
    }

    let (sun_x, sun_y) = (0.72, 0.22);
    let distance = ((x - sun_x) * 2.5).hypot(y - sun_y);

    if distance < 0.06 {
        return [1., 0.97, 0.85];
    }

    let sky = y / ridge;

    [0.18 + 0.6 * sky, 0.4 + 0.45 * sky, 0.85 + 0.1 * sky].map(|value| value.min(1.))
}

/// Paints the gray ramp and the picture below the title at `top`.
pub fn paint(canvas: &mut Canvas, white: f32, pq: bool, top: usize, bottom: usize) {
    let transform = pq.then(|| transform(white));
    let left = canvas.width / 16;
    let width = canvas.width - 2 * left;
    let ramp_height = (bottom - top) / 5;

    for index in 0..RAMP_PATCHES {
        let code = index as f32 / (RAMP_PATCHES - 1) as f32;
        let from = index * width / RAMP_PATCHES;
        let to = (index + 1) * width / RAMP_PATCHES;

        canvas.fill(
            left + from,
            top,
            to - from,
            ramp_height,
            pixel([code; 3], transform.as_ref()),
        );
    }

    let picture_top = top + ramp_height + ramp_height / 4;
    let picture_height = bottom - picture_top;

    for row in 0..PICTURE_ROWS {
        for column in 0..PICTURE_COLUMNS {
            let (x0, x1) = (
                column * width / PICTURE_COLUMNS,
                (column + 1) * width / PICTURE_COLUMNS,
            );
            let (y0, y1) = (
                row * picture_height / PICTURE_ROWS,
                (row + 1) * picture_height / PICTURE_ROWS,
            );

            canvas.fill(
                left + x0,
                picture_top + y0,
                x1 - x0,
                y1 - y0,
                pixel(picture(column, row), transform.as_ref()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramp_nits_follow_gamma_2_2_at_the_candidate_white() {
        let transform = transform(300.);

        for code in [0., 0.25, 0.5, 1.] {
            let nits = stilra_color::pq_decode(transform.pixel([code; 3])[1]);

            assert!((nits - 300. * f32::powf(code, 2.2)).abs() < 0.5 + nits * 0.01);
        }
    }

    #[test]
    fn picture_colors_are_valid_signals() {
        for row in 0..PICTURE_ROWS {
            for column in 0..PICTURE_COLUMNS {
                assert!(picture(column, row).iter().all(|v| (0. ..=1.).contains(v)));
            }
        }
    }
}
