//! Changing the output size or the output set while running (headless outputs
//! added at startup).

use super::outputs;
use crate::render::Damage;
use crate::state::{PixelStorage, State};

impl State {
    pub(crate) fn frame_bytes(&self) -> usize {
        self.w as usize * self.h as usize * 4
    }

    /// Places outputs in the logical space and the canvas, and reallocates
    /// the canvas when its size changed.
    pub(super) fn repack_outputs(&mut self) {
        outputs::place_in_row(&mut self.outputs);
        let (w, h) = outputs::pack(&mut self.outputs);

        if (w, h) != (self.w, self.h) {
            self.resize_canvas(w, h);
        }

        self.scale = self.outputs[0].scale;
        self.follow_cursor_scale();
    }

    fn resize_canvas(&mut self, w: i32, h: i32) {
        // Both read the old canvas size, so they run before it changes.
        self.stop_direct_captures();
        self.capture_canvas_changed();

        self.w = w;
        self.h = h;
        // Capture readback reallocates the frame at the new size on demand.
        self.frame = PixelStorage::default();

        if let Some(output) = &mut self.render.output_color {
            output.resize_memory(w, h);
        }

        self.presented = None;
        self.dirty = Damage::new(w, h);

        for surface in &mut self.surfaces {
            surface.damage = Damage::new(w, h);
        }

        // Notice banners are placed for the old size.
        self.banner = None;
        self.notice.previous = None;

        let x = self.hover.position.0.clamp(0.0, f64::from(w - 1));
        let y = self.hover.position.1.clamp(0.0, f64::from(h - 1));
        self.hover.position = (x, y);
    }

    /// Resends output state, damages the canvas, gives every output its
    /// monitor and relayouts.
    pub(super) fn outputs_changed(&mut self) {
        self.damage_output_layout(self.bounds());
        self.refresh_output_layout();
    }

    pub(super) fn damage_output_layout(&mut self, area: wm_core::layout::Rect) {
        self.dirty.add(area);
    }

    pub(super) fn refresh_output_layout(&mut self) {
        self.announce_scale();
        self.sync_output_monitors();
        self.arrange();
    }

    pub(super) fn sync_output_monitors(&mut self) {
        self.model.set_monitors(
            self.outputs
                .iter()
                .map(|output| (output.canvas, output.logical_size())),
        );
        self.sync_output_gap_scales();
    }
}
