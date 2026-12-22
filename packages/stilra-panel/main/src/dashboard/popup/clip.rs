//! Input clip of a popup whose surface is taller than its body.

use super::*;
use crate::dashboard::drawer::POPOVER_SHADOW;

// Reserve the expanded surface once. Exclude its transparent tail from input
// without asking the compositor to reposition on every disclosure frame.
pub(super) struct PanelClip {
    region: wayland_client::protocol::wl_region::WlRegion,
    pub(super) height: i32,
    width: i32,
}

impl PanelClip {
    pub(super) fn new(compositor: &WlCompositor, queue: &QueueHandle<State>) -> Self {
        Self {
            region: compositor.create_region(queue, ()),
            height: 0,
            width: 0,
        }
    }

    pub(super) fn apply(
        &mut self,
        surface: &WlSurface,
        (width, height): (i32, i32),
        wanted: i32,
    ) -> i32 {
        let body = wanted.min(height - 2 * POPOVER_SHADOW).max(0);
        if self.height != body || self.width != width {
            if self.width > 0 {
                self.region
                    .subtract(0, 0, self.width, self.height + 2 * POPOVER_SHADOW);
            }
            self.region.add(0, 0, width, body + 2 * POPOVER_SHADOW);
            surface.set_input_region(Some(&self.region));
            self.width = width;
            self.height = body;
        }
        body
    }
}

impl Drop for PanelClip {
    fn drop(&mut self) {
        self.region.destroy();
    }
}
