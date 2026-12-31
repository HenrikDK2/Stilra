//! Readback of downscale targets: unsubmitted commits are buffer-size rows,
//! resampled on the CPU the way the GPU pass would (`vk::downscale`).
use super::super::super::texture::Texture;
use super::super::{Area, BYTES_PER_PIXEL};
use stilra_sys_vulkan_resources::downscale_math::inner;

/// Readback geometry: texture size, and the buffer size of a downscale target.
#[derive(Clone, Copy)]
pub struct Layout {
    pub size: (u32, u32),
    pub downscaled: Option<(u32, u32)>,
}

impl Layout {
    #[inline]
    pub fn of(texture: &Texture) -> Self {
        let [width, height] = texture.size();
        Self {
            size: (width, height),
            downscaled: texture.downscaled(),
        }
    }
}

/// BLIT sees all the writes before it samples. A newer patch can supply
/// only one of a pixel's four taps at the edge of an older scissor.
pub fn composed_rows<'a>(
    base: &'a super::super::Pending,
    newer: &[super::super::Pending],
) -> std::borrow::Cow<'a, [u8]> {
    let area = base.area;
    let stride = area.width as usize * BYTES_PER_PIXEL;
    // SAFETY: pending commits are written on the CPU; no command writes them.
    let base_bytes = unsafe { base.staging.dump_bytes() };
    let mut rows = std::borrow::Cow::Borrowed(&base_bytes[..stride * area.height as usize]);
    for patch in newer {
        let rect = patch.area;
        let x = area.x.max(rect.x) as usize;
        let y = area.y.max(rect.y) as usize;
        let end_x =
            (area.x as usize + area.width as usize).min(rect.x as usize + rect.width as usize);
        let end_y =
            (area.y as usize + area.height as usize).min(rect.y as usize + rect.height as usize);
        if x >= end_x || y >= end_y {
            continue;
        }

        // SAFETY: as above.
        let source = unsafe { patch.staging.dump_bytes() };
        let count = (end_x - x) * BYTES_PER_PIXEL;
        let target = rows.to_mut();
        for row in y..end_y {
            let from = ((row - rect.y as usize) * rect.width as usize + x - rect.x as usize)
                * BYTES_PER_PIXEL;
            let to = (row - area.y as usize) * stride + (x - area.x as usize) * BYTES_PER_PIXEL;
            target[to..to + count].copy_from_slice(&source[from..from + count]);
        }
    }
    rows
}

/// Writes the physical pixels whose bilinear taps lie in `area` of packed
/// `rows`, as BLIT's cropped path samples them, into `out`.
pub fn overlay(area: Area, rows: &[u8], buffer: (u32, u32), physical: (u32, u32), out: &mut [u8]) {
    let Some(pixels) = inner(area, buffer, physical) else {
        return;
    };
    let taps = |pixel: i32, buffer: u32, physical: u32, start: i32| {
        let position = (f64::from(pixel) + 0.5) * f64::from(buffer) / f64::from(physical) - 0.5;
        let corner = position.floor();
        let weight = ((position - corner) * 256.0).floor() / 256.0;
        let clamp = |texel: f64| (texel.max(0.0) as i64).min(i64::from(buffer) - 1);
        let first = (clamp(corner) - i64::from(start)) as usize;
        let second = (clamp(corner + 1.0) - i64::from(start)) as usize;
        (first, second, weight as f32)
    };
    let row = area.width as usize * BYTES_PER_PIXEL;
    let texel = |x: usize, y: usize, channel: usize| {
        f32::from(rows[y * row + x * BYTES_PER_PIXEL + channel])
    };

    for y in pixels.y..pixels.y + pixels.height as i32 {
        let (top, bottom, wy) = taps(y, buffer.1, physical.1, area.y);
        let line = y as usize * physical.0 as usize;
        for x in pixels.x..pixels.x + pixels.width as i32 {
            let (left, right, wx) = taps(x, buffer.0, physical.0, area.x);
            let at = (line + x as usize) * BYTES_PER_PIXEL;
            for channel in 0..BYTES_PER_PIXEL {
                let upper = mix(texel(left, top, channel), texel(right, top, channel), wx);
                let lower = mix(
                    texel(left, bottom, channel),
                    texel(right, bottom, channel),
                    wx,
                );
                out[at + channel] = mix(upper, lower, wy).round() as u8;
            }
        }
    }
}

fn mix(from: f32, to: f32, weight: f32) -> f32 {
    from + (to - from) * weight
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn uniform_commits_resample_to_their_color() {
        let (buffer, physical) = ((40, 20), (30, 15));
        let area = Area {
            x: 8,
            y: 4,
            width: 16,
            height: 8,
        };
        let rows = [7, 70, 140, 255].repeat(16 * 8);
        let mut out = vec![0; 30 * 15 * 4];
        overlay(area, &rows, buffer, physical, &mut out);

        let written = inner(area, buffer, physical).unwrap();
        let at = ((written.y as usize * 30) + written.x as usize) * 4;
        assert_eq!(out[at..at + 4], [7, 70, 140, 255]);
        assert_eq!(out[..4], [0; 4]);
    }
}
