//! The hash of the alpha bytes a corner probe can sample, read from the client buffer.

use super::{CornerKey, corner_key_supported};
use stilra_sys::memory::Mapping;
use wm_buffer::shm::Buffer;
use wm_state::Surface;

/// Hash of the alpha bytes of every buffer pixel a corner probe can sample.
pub(super) fn corner_alpha_hash(
    key: &CornerKey,
    surface: &Surface,
    buffer: &Buffer,
    map: &Mapping,
) -> Option<u64> {
    if !corner_key_supported(surface) {
        return None;
    }

    let geometry = key.geometry;
    let limit = (geometry.w.min(geometry.h) / 2 - 1).min(surface.scale.to_physical(36));
    // Probes reach `limit` pixels in from a corner; bilinear taps add one more.
    let reach = limit.max(0) + 2;
    let across = probe_span(key, geometry.x, geometry.w, reach, true, buffer.w);
    let down = probe_span(key, geometry.y, geometry.h, reach, false, buffer.h);
    let mut hash = 0x9E37_79B9_7F4A_7C15_u64;
    let mut block = Vec::new();

    for (y, rows) in down {
        for (x, columns) in across {
            let width = columns as usize * 4;
            let source = buffer.offset + y as usize * buffer.stride + x as usize * 4;
            hash = hash_block(
                hash,
                map,
                Probe {
                    offset: source,
                    stride: buffer.stride,
                    width,
                    rows: rows as usize,
                },
                &mut block,
            )?;

            hash ^= hash >> 29;
        }
    }

    Some(hash)
}

/// The two buffer ranges `(start, length)` along one axis that hold the probes near
/// the geometry edges at `start` and `start + size` (image pixels).
fn probe_span(
    key: &CornerKey,
    start: i32,
    size: i32,
    reach: i32,
    across: bool,
    limit: i32,
) -> [(i32, i32); 2] {
    let map = |value: i32, up: bool| -> i32 {
        let Some(placement) = key.placement else {
            return value;
        };

        let (crop, physical) = if across {
            ((placement.crop.0, placement.crop.2), placement.physical.0)
        } else {
            ((placement.crop.1, placement.crop.3), placement.physical.1)
        };
        let scaled = i64::from(value) * i64::from(crop.1);
        let physical = i64::from(physical.max(1));

        let mapped = if up {
            (scaled + physical - 1).div_euclid(physical) + 1
        } else {
            scaled.div_euclid(physical) - 1
        };

        (i64::from(crop.0) + mapped).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    };

    let range = |from: i32, to: i32| {
        let low = map(from, false).clamp(0, limit);
        let high = map(to, true).clamp(low, limit);

        (low, high - low)
    };

    [
        range(start - 1, start + reach),
        range(start + size - reach, start + size + 1),
    ]
}

/// One corner block in the client buffer: `rows` rows of `width` bytes, `stride` apart.
pub struct Probe {
    pub offset: usize,
    pub stride: usize,
    pub width: usize,
    pub rows: usize,
}

/// A size-sealed mapping lends the checked span. Only hash the pixels of
/// each probe row, never the gap between the left and right corner blocks.
pub fn hash_block(
    mut hash: u64,
    map: &Mapping,
    probe: Probe,
    scratch: &mut Vec<u8>,
) -> Option<u64> {
    let Probe {
        offset,
        stride,
        width,
        rows,
    } = probe;

    if width == 0 || rows == 0 {
        return Some(hash);
    }

    let mut visit = |pixels: &[u8]| {
        for pixel in pixels.as_chunks::<4>().0 {
            hash = (hash ^ u64::from(pixel[3])).wrapping_mul(0x0000_0100_0000_01B3);
        }
    };

    if width <= stride
        && let Some(data) = map.image(offset, stride, width, rows)
    {
        for row in data.chunks(stride) {
            visit(&row[..width]);
        }
    } else {
        // Unsealed pools can shrink during the read. Keep the kernel copy.
        scratch.resize(width.checked_mul(rows)?, 0);
        if !map.copy_rows(offset, stride, scratch, width, width, rows) {
            return None;
        }
        visit(scratch);
    }

    Some(hash)
}
