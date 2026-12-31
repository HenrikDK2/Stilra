//! Entry points for this crate's allocation tests and microbenchmarks.

use super::{Format, ImageSize, planes};
use std::hint::black_box;

/// Builds the copy regions of one NV12 frame, as every dma-buf copy does.
pub fn copy_regions_nv12() -> usize {
    let size = ImageSize {
        width: black_box(1920),
        height: black_box(1080),
    };
    planes::copy_regions(black_box(Format::NV12), &size).len()
}
