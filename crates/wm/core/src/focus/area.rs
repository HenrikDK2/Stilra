//! Usable area: the output rectangle minus space reserved by layer surfaces.

use super::Desktop;
use crate::floating::bounded;
use crate::layout::Rect;

impl Desktop {
    pub fn usable_area(&self) -> Rect {
        self.area
    }

    /// Retiles every workspace for a new usable area and moves floating
    /// windows, including saved floating rectangles, along with it.
    pub fn set_usable_area(&mut self, area: Rect) {
        if area == self.area {
            return;
        }

        let old = self.area;
        self.area = area;

        for i in 0..self.spaces.len() {
            for window in &mut self.spaces[i].windows {
                if window.floating {
                    window.rect = relocate(window.rect, old, area);
                }

                if let Some(saved) = &mut window.saved {
                    *saved = relocate(*saved, old, area);
                }
            }

            self.retile(i);
        }
    }
}

// Keep fully visible floating windows inside the new work area where they fit.
// Preserve deliberate off-screen placement relative to the old usable origin.
fn relocate(rect: Rect, old: Rect, area: Rect) -> Rect {
    let mut moved = rect;
    moved.x += area.x - old.x;
    moved.y += area.y - old.y;

    if rect.clip(old) == rect {
        moved.x = moved.x.min(area.x + (area.w - rect.w).max(0));
        moved.y = moved.y.min(area.y + (area.h - rect.h).max(0));
    }

    bounded(moved, area)
}
