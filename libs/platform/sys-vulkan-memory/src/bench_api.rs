//! Entry points for this crate's allocation tests and microbenchmarks.

use super::Area;
use super::upload_region::{imported_copy_region, upload_region_valid};
use std::hint::black_box;

/// Validates one damaged rectangle of a 1080p upload and builds its copy region.
pub fn damage_copy_region() -> bool {
    let rect = black_box(Area {
        x: 64,
        y: 128,
        width: 640,
        height: 360,
    });
    let size = black_box((1920, 1080));
    let stride = black_box(1920 * 4);

    imported_copy_region(rect, size, (stride * 1080) as u64, 0, stride).is_some()
        && !upload_region_valid(rect, size, black_box(&[]), 0, 4)
}
