//! Content state of a popup that changes without a new surface: scale, pages, status text.

use super::*;

impl Popup {
    /// The surface scale changed: drop the buffer and repaint at the new size.
    pub fn rescale(&mut self) {
        self.target.reset();
        self.pixels.clear();
        self.dirty = true;
    }
}
