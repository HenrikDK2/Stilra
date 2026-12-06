//! Changing the output size or the output set while running (nested host
//! window resized, headless outputs added at startup).

use super::outputs;
use crate::render::Damage;
use crate::state::{PixelStorage, State};

impl State {
    pub(crate) fn frame_bytes(&self) -> usize {
        self.w as usize * self.h as usize * 4
    }

    pub(crate) fn ensure_software_frame(&mut self) {
        if self.frame.is_empty() {
            self.frame = PixelStorage::output(self.frame_bytes());
            self.dirty.add(self.bounds());
        }
    }

    pub(super) fn trace_output_size(&mut self) {
        let (w, h) = (self.w, self.h);
        let (logical_w, logical_h) = self.outputs[0].logical_size();
        let text = format!("output-size {w}x{h} logical {logical_w}x{logical_h}");

        self.trace.push(crate::trace::Event::Text(text.into()));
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

    pub(crate) fn nested_outputs_resized(&mut self) {
        self.repack_outputs();
        self.trace_outputs();
        self.outputs_changed();
    }

    fn resize_canvas(&mut self, w: i32, h: i32) {
        // Both read the old frame, so they run before it is replaced.
        self.import_first_buffer(false);
        self.restore_frame_image();
        self.stop_direct_captures();
        self.capture_canvas_changed();

        self.w = w;
        self.h = h;
        let frame_bytes = self.frame_bytes();

        let software_headless = !self.presentation_clock
            && !self.fake_kms_clock
            && self.scanout.is_none()
            && self.gpu.is_none();

        if self.gpu.is_some() {
            self.frame = PixelStorage::default();
        } else if software_headless {
            // Software headless repaints the canvas before flushing captures or dumping it.
            self.frame.resize_for_repaint(frame_bytes);
        } else {
            self.frame = PixelStorage::output(frame_bytes);
        }

        if let Some(output) = &mut self.output_color {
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

        let x = self.host.position.0.clamp(0.0, f64::from(w - 1));
        let y = self.host.position.1.clamp(0.0, f64::from(h - 1));
        self.host.position = (x, y);
    }

    /// Resends output state, damages the canvas, gives every output its
    /// monitor and relayouts.
    pub(super) fn outputs_changed(&mut self) {
        self.damage_output_layout(self.bounds());
        self.refresh_output_layout();
    }

    pub(super) fn damage_output_layout(&mut self, area: wm_core::layout::Rect) {
        self.dirty.add(area);

        for surface in &self.surfaces {
            self.backdrop.damage(surface.id, area, &mut self.dirty);
        }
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
