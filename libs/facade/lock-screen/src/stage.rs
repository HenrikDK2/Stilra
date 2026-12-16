//! Paints a sign-in band in motion: the clock, the card and the controls each fade in or out
//! (and the first two travel) over the backdrop already in the band. Opaque pixels stay opaque.

use crate::{
    motion::Levels,
    sign_in::{self, Layout},
};
use stilra_app::Size;
use stilra_ui::{Rect, Scale};

/// Linear mix of two opaque pixels by `amount` (0 keeps `base`, 1 keeps `top`).
pub(crate) fn mix(base: u32, top: u32, amount: u32) -> u32 {
    // Red and blue share one word and green another, so a channel pair mixes per multiply.
    let (rb, green) = (0x00ff_00ff, 0x0000_ff00);
    let pair = |mask: u32| (base & mask) * (256 - amount) + (top & mask) * amount;

    0xff00_0000 | ((pair(rb) >> 8) & rb) | ((pair(green) >> 8) & green)
}

/// Mix each row of `pixels` (`width` wide) from its gradient colour (0) to its own pixels (1).
pub(crate) fn crossfade(pixels: &mut [u32], width: usize, rows: &[u32], amount: f32) {
    let amount = (amount * 256.0) as u32;

    for (row, color) in pixels.chunks_mut(width).zip(rows) {
        for pixel in row {
            *pixel = mix(*color, *pixel, amount);
        }
    }
}

/// Paint `band` of a surface. `pixels` holds the band's rows over the backdrop; `paint` draws
/// one logical area of the band with the given layout. Without motion this is a single call.
pub fn paint_band(
    pixels: &mut [u32],
    (band, scale): (Rect, Scale),
    surface: (Size, bool),
    levels: Levels,
    scratch: &mut Vec<u32>,
    mut paint: impl FnMut(&mut [u32], Rect, &Layout),
) {
    let (size, sleep) = surface;

    if levels.settled() {
        return paint(pixels, band, &sign_in::layout(size, sleep));
    }

    let physical = band.scaled(scale);
    let width = pixels.len() / physical.height.max(1) as usize;
    let probe = sign_in::layout(size, sleep);
    let [clock_end, card_end] = probe.motion_rows();
    let (clock_dy, card_dy) = levels.offsets(|per_thousand| probe.travel(per_thousand));
    let edge = size.height as i32;
    let zones = [
        (0, clock_end, levels.clock, (clock_dy, 0)),
        (clock_end, card_end, levels.card, (0, card_dy)),
        (card_end, edge.max(card_end), levels.chrome, (0, 0)),
    ];

    for (top, bottom, level, (clock, card)) in zones {
        let rows = band.intersection(Rect::from_edges(0, top, size.width as i32, bottom));

        if rows.is_empty() {
            continue;
        }

        let area = rows.scaled(scale);
        let first = (area.y - physical.y).max(0) as usize * width;
        let slice = &mut pixels[first..][..area.height as usize * width];
        let layout = sign_in::layout(size, sleep).lifted(clock, card);

        if level >= 1.0 {
            paint(slice, rows, &layout);
            continue;
        }

        scratch.clear();
        scratch.extend_from_slice(slice);
        paint(slice, rows, &layout);
        let amount = (level.clamp(0.0, 1.0) * 256.0) as u32;

        // Rows the paint left alone (most of a zone) already show the backdrop.
        for (row, base) in slice
            .chunks_mut(width.max(1))
            .zip(scratch.chunks(width.max(1)))
        {
            if row != base {
                for (pixel, base) in row.iter_mut().zip(base) {
                    *pixel = mix(*base, *pixel, amount);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_blends_channels_and_keeps_alpha_opaque() {
        assert_eq!(mix(0xff00_0000, 0xffff_ffff, 0), 0xff00_0000);
        assert_eq!(mix(0xff00_0000, 0xffff_ffff, 256), 0xffff_ffff);
        assert_eq!(mix(0xff00_0000, 0xff80_80ff, 128), 0xff40_407f);
    }

    #[test]
    fn hidden_content_leaves_the_backdrop_untouched() {
        let size = Size::new(200, 200);
        let band = Rect::new(0, 0, 200, 200);
        let mut pixels = vec![0xff10_2030; 200 * 200];
        let hidden = Levels::HIDDEN;
        let mut scratch = Vec::new();
        let mut painted = 0;

        paint_band(
            &mut pixels,
            (band, 1.into()),
            (size, false),
            hidden,
            &mut scratch,
            |slice, _, _| {
                painted += 1;
                slice.fill(0xffff_ffff);
            },
        );

        assert!(painted >= 2);
        assert!(pixels.iter().all(|&pixel| pixel == 0xff10_2030));
    }
}
