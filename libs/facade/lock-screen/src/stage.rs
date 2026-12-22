//! Paints a sign-in band in motion: the clock, the card and the controls each fade in or out
//! (and the first two travel) over the backdrop already in the band. Opaque pixels stay opaque.

use crate::{
    motion::Levels,
    sign_in::{self, Layout},
};
use stilra_app::Size;
use stilra_sys::memory::{pixel_bytes, pixel_bytes_mut};
use stilra_ui::{Rect, Scale};

/// Write the opaque pixels of `base` to `target`, moved towards those of `top` by `level`
/// (0 shows `base`, 1 shows `top`).
fn mix(target: &mut [u32], base: &[u32], top: &[u32], level: f32) {
    let weight = (level.clamp(0.0, 1.0) * 256.0) as u16;
    let sources = pixel_bytes(base).iter().zip(pixel_bytes(top));

    // PERF: one plain loop over bytes, which the compiler turns into sixteen channels per step.
    for (out, (base, top)) in pixel_bytes_mut(target).iter_mut().zip(sources) {
        *out = ((u16::from(*base) * (256 - weight) + u16::from(*top) * weight) >> 8) as u8;
    }
}

/// Write `pixels` (`width` wide) to `target`, each row coming in over its gradient colour.
fn crossfade(
    target: &mut [u32],
    (pixels, width): (&[u32], usize),
    colors: &[u32],
    level: f32,
    line: &mut Vec<u32>,
) {
    let rows = target.chunks_mut(width).zip(pixels.chunks(width));

    for ((target, pixels), color) in rows.zip(colors) {
        line.clear();
        line.resize(target.len(), *color);
        mix(target, line, pixels, level);
    }
}

/// Write rows of the `blurred` wallpaper (`width` wide) to `target`: over the colours of a
/// `gradient` while it comes in, and towards the `sharp` picture while the blur clears.
pub(crate) fn wallpaper(
    target: &mut [u32],
    (blurred, width): (&[u32], usize),
    gradient: Option<(&[u32], f32)>,
    sharp: Option<(&[u32], f32)>,
    scratch: &mut Vec<u32>,
) {
    match (gradient, sharp) {
        (None, None) => target.copy_from_slice(blurred),
        (None, Some((sharp, level))) => mix(target, blurred, sharp, level),
        (Some((colors, level)), sharp) => {
            crossfade(target, (blurred, width), colors, level, scratch);

            if let Some((sharp, level)) = sharp {
                scratch.clear();
                scratch.extend_from_slice(target);
                mix(target, scratch, sharp, level);
            }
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

        // The backdrop of the zone, then room for one painted row.
        scratch.clear();
        scratch.extend_from_slice(slice);
        scratch.resize(slice.len() + width, 0);
        let (backdrop, painted) = scratch.split_at_mut(slice.len());
        paint(slice, rows, &layout);

        // Rows the paint left alone (most of a zone) already show the backdrop.
        for (row, base) in slice
            .chunks_mut(width.max(1))
            .zip(backdrop.chunks(width.max(1)))
        {
            if row != base {
                painted.copy_from_slice(row);
                mix(row, base, painted, level);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_channel_mixes_as_a_rounded_down_share_and_stays_opaque() {
        let opaque = |value: u32| 0xff00_0000 | (value * 0x01_01_01);
        let base: Vec<u32> = (0..=255).map(opaque).collect();
        let mut mixed = vec![0; base.len()];

        for weight in 0..=256 {
            for value in [0, 1, 127, 128, 254, 255] {
                mix(
                    &mut mixed,
                    &base,
                    &vec![opaque(value); base.len()],
                    weight as f32 / 256.0,
                );
                let share = |base: u32| (base * (256 - weight) + value * weight) >> 8;
                assert!((0..=255).map(share).map(opaque).eq(mixed.iter().copied()));
            }
        }
    }

    #[test]
    fn a_crossfade_starts_on_each_rows_gradient_colour() {
        let (pixels, colors) = (vec![0xff80_80ff; 6], [0xff00_0000, 0xff40_4040]);
        let mut target = vec![0; 6];
        let mut fade = |level| {
            crossfade(&mut target, (&pixels, 3), &colors, level, &mut Vec::new());
            [target[0], target[2], target[3], target[5]]
        };

        assert_eq!(fade(0.0), [colors[0], colors[0], colors[1], colors[1]]);
        assert_eq!(
            fade(0.5),
            [0xff40_407f, 0xff40_407f, 0xff60_609f, 0xff60_609f]
        );
        assert_eq!(fade(1.0), [pixels[0]; 4]);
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
