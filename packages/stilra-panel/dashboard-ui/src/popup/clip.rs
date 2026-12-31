//! Input clip of a popup whose surface is taller than its body.

use panel_dashboard::drawer::POPOVER_SHADOW;
use wayland_client::{
    Dispatch, QueueHandle,
    protocol::{wl_compositor::WlCompositor, wl_region::WlRegion, wl_surface::WlSurface},
};

// Reserve the expanded surface once. Exclude its transparent tail from input
// without asking the compositor to reposition on every disclosure frame.
pub struct PanelClip {
    region: WlRegion,
    pub height: i32,
    width: i32,
}

impl PanelClip {
    pub fn new<S: Dispatch<WlRegion, ()> + 'static>(
        compositor: &WlCompositor,
        queue: &QueueHandle<S>,
    ) -> Self {
        Self {
            region: compositor.create_region(queue, ()),
            height: 0,
            width: 0,
        }
    }

    pub fn apply(&mut self, surface: &WlSurface, (width, height): (i32, i32), wanted: i32) -> i32 {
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
