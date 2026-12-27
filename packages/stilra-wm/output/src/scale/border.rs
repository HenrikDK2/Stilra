//! Window border width in physical pixels: `BORDER` logical pixels at the
//! scale of the output the window is on.

use super::Scale;
use wm_core_api::layout::BORDER;

/// Border width in physical pixels on each side of a tile at `scale`;
/// never thinner than 1 px.
pub fn width(scale: Scale) -> i32 {
    scale.to_physical(BORDER).max(1)
}
