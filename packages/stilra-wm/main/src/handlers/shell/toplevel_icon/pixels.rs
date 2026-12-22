//! Copies icon pixels out of client memory, shrunk to the stored size.

use super::{IconImage, MAX_STORED_SIDE};
use crate::handlers::Buffer;

/// Largest accepted image side and per-icon copy attempts.
const MAX_SIDE: i32 = 512;
const MAX_COPY_ATTEMPTS: usize = 8;

/// Copy a square shm buffer's pixels, downscaling accepted variants larger than `MAX_STORED_SIDE`.
pub(super) fn read(shm: &Buffer, scale: i32, attempts: &mut usize) -> Option<IconImage> {
    let _tag = stilra_sys_profiling::heap_profile::Tag::new(
        stilra_sys_profiling::heap_profile::Subsystem::Icons,
    );

    let size = shm.w;

    if !(1..=MAX_SIDE).contains(&size) || shm.ten_bit || *attempts >= MAX_COPY_ATTEMPTS {
        return None;
    }

    // Charge before allocating, even if a truncated pool makes the copy fail.
    *attempts += 1;
    let map = shm.read_mapping().ok()?;
    let row_bytes = size as usize * 4;
    let mut bytes = vec![0; row_bytes * size as usize];

    // The pool fd is a local file (checked at CreatePool); the kernel-mediated copy
    // cannot SIGBUS if the client truncates it.
    if !map.copy_rows(
        shm.offset,
        shm.stride,
        &mut bytes,
        row_bytes,
        row_bytes,
        size as usize,
    ) {
        return None;
    }

    let opaque = if shm.alpha { 0 } else { 0xff00_0000 };
    let stored = size.min(MAX_STORED_SIDE);
    let pixels = if stored < size {
        downscale_square(&bytes, size as usize, stored as usize, opaque)
    } else {
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| u32::from_le_bytes(*pixel) | opaque)
            .collect()
    };

    Some(IconImage {
        size: stored,
        buffer_size: size,
        scale: scale.max(1),
        pixels,
    })
}

fn downscale_square(source: &[u8], src_side: usize, dst_side: usize, opaque: u32) -> Vec<u32> {
    let mut out = Vec::with_capacity(dst_side * dst_side);
    for dy in 0..dst_side {
        let y0 = dy * src_side / dst_side;
        let y1 = ((dy + 1) * src_side / dst_side).max(y0 + 1).min(src_side);
        for dx in 0..dst_side {
            let x0 = dx * src_side / dst_side;
            let x1 = ((dx + 1) * src_side / dst_side).max(x0 + 1).min(src_side);
            let mut sum = [0u32; 4];
            let mut count = 0u32;
            for y in y0..y1 {
                for x in x0..x1 {
                    let off = (y * src_side + x) * 4;
                    for (acc, &byte) in sum.iter_mut().zip(&source[off..off + 4]) {
                        *acc += u32::from(byte);
                    }
                    count += 1;
                }
            }
            let pixel = sum.map(|channel| (channel / count) as u8);
            out.push(u32::from_le_bytes(pixel) | opaque);
        }
    }
    out
}
