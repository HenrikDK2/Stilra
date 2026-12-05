//! Window border width in physical pixels: `BORDER` logical pixels at the
//! output scale. One value per process, since wm drives one output scale.

use super::Scale;
use std::sync::atomic::{AtomicI32, Ordering};
use wm_core::layout::BORDER;

static WIDTH: AtomicI32 = AtomicI32::new(BORDER);

/// Sets the border width for output scale `scale`; never thinner than 1 px.
pub fn set(scale: Scale) {
    WIDTH.store(scale.to_physical(BORDER).max(1), Ordering::Relaxed);
}

/// Border width in physical pixels on each side of a tile.
pub fn width() -> i32 {
    WIDTH.load(Ordering::Relaxed)
}
