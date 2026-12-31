//! Device-free entry points for `benches/hot_paths.rs` and the allocation tests.

use super::Area;
use std::hint::black_box;

const RECT: Area = Area {
    x: 64,
    y: 32,
    width: 128,
    height: 96,
};

/// Drops the superseded entries of a commit list refilled in `scratch`.
pub fn supersede_commits(scratch: &mut Vec<u32>) -> u32 {
    scratch.clear();
    scratch.extend(0..16);
    let mut dropped = 0;
    stilra_sys_vulkan_commit::commit_copy::drain_covered(
        scratch,
        |entry| black_box(*entry).is_multiple_of(2),
        |entry| dropped += entry,
    );
    dropped
}

/// Scissors of a downscale whose upload wrote sixteen rectangles.
pub fn downscale_scissors() -> u32 {
    let written = black_box([RECT; 16]);
    stilra_sys_vulkan_effects::downscale::scissors(false, &written, (3840, 2160), (2560, 1440))
        .map(|scissor| scissor.width)
        .sum()
}

/// Clips to encode again after a veil and four sprites.
pub fn post_capture_clips() -> u32 {
    let shade = black_box([(RECT, [0.0; 4])]);
    let sprites = black_box([(1, RECT, RECT); 4]);
    let post = super::HdrPostCapture {
        shade: &shade,
        sprites: &sprites,
        overlay: &[],
    };
    post.reencoded().map(|clip| clip.width).sum()
}
