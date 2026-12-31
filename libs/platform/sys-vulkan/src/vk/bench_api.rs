//! Entry points for this crate's allocation tests and microbenchmarks.

use super::Format;
use super::external::regions_len;
use std::hint::black_box;

/// Builds the copy regions of one NV12 frame, as every dma-buf copy does.
pub fn copy_regions_nv12() -> usize {
    regions_len(black_box(Format::NV12), black_box(1920), black_box(1080))
}
