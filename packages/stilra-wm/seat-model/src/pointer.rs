//! The pointer: where it is, what it is over, its image and its locks.

use crate::{coalesce::Coalesce, input_lock::InputLock};
use std::cell::Cell;
use wm_input::{cursor::Cursor, hover::Hover};

#[derive(Default)]
pub struct PointerState {
    /// Pointer position and the surface under it.
    pub hover: Hover,
    /// Pointer motion held back until the coalescing interval ends.
    pub motion: Coalesce,
    /// A pointer event group has reached a client queue since the last flush.
    pub frame_queued: Cell<bool>,
    pub consumed_buttons: u8,
    pub cursor: Cursor,
    pub lock: InputLock,
}
