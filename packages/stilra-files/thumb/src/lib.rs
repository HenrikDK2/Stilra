//! Thumbnail decoding, disk cache, video thumbnails, and desktop launcher icons.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

pub mod launcher;
pub mod thumb;

/// Worker count for parallel thumbnail decoding.
#[inline]
pub fn thumbnail_workers() -> usize {
    std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1)
        .min(4)
}
