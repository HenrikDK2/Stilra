//! The pointer as capture buffers show it.

use wm_core::layout::Rect;

/// What a buffer shows of the pointer: a rectangle and the image version.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Drawn {
    pub rect: Rect,
    pub generation: u64,
}
