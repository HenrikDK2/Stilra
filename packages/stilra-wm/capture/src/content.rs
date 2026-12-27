//! What a capture session shows and the buffers that takes.

use crate::target::{ARGB8888, XRGB8888};
use wm_core_api::layout::Rect;

/// What the frames of a capture session show.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Content {
    /// An image source: the composed output, or the one toplevel the
    /// session captures. `cursor` embeds the pointer sprite (`paint_cursors`, `overlay_cursor`).
    Output { cursor: bool },
    /// The pointer sprite, for the capture session of a cursor session.
    Cursor,
}

impl Content {
    /// DRM fourcc of the session's buffers.
    pub fn fourcc(self) -> [u8; 4] {
        match self {
            Self::Output { .. } => XRGB8888,
            Self::Cursor => ARGB8888,
        }
    }

    /// The image a buffer holds: the output at `output`, or the cursor image (`sprite` size).
    pub fn area(self, output: Rect, sprite: (i32, i32)) -> Rect {
        match self {
            Self::Output { .. } => output,
            Self::Cursor => Rect::new(0, 0, sprite.0, sprite.1),
        }
    }
}
