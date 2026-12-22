use super::Coalesce;
use crate::input::hover::Hover;
use std::cell::Cell;

/// The pointer: where it is, what it is over, its image and its locks.
#[derive(Default)]
pub(crate) struct PointerState {
    /// Pointer position and the surface under it.
    pub(crate) hover: Hover,
    /// Pointer motion held back until the coalescing interval ends.
    pub(crate) motion: Coalesce,
    /// A pointer event group has reached a client queue since the last flush.
    pub(crate) frame_queued: Cell<bool>,
    pub(crate) consumed_buttons: u8,
    pub(crate) cursor: crate::handlers::cursor_shape::Cursor,
    pub(crate) lock: crate::handlers::input_lock::InputLock,
}
