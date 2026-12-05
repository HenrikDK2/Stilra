//! Changing the output size or the output set while running (nested host
//! window resized, headless outputs added at startup).

use super::{PixelStorage, State, outputs};
use crate::render::Damage;

impl State {
    /// Moves the primary output to `w` x `h` pixels: reallocates the frame,
    /// damages everything, resends output state to clients and relayouts, so
    /// layer surfaces (panel, wallpaper) get their new size.
    ///
    /// Running captures end: their buffers have the old size. Only the nested
    /// backend calls this; KMS and GPU outputs keep their startup size.
    pub fn resize_output(&mut self, w: i32, h: i32) {
        let primary = &mut self.outputs[0].canvas;

        if w <= 0 || h <= 0 || (w, h) == (primary.w, primary.h) {
            return;
        }

        primary.w = w;
        primary.h = h;
        self.repack_outputs();

        let (logical_w, logical_h) = self.outputs[0].logical_size();
        let text = format!("output-size {w}x{h} logical {logical_w}x{logical_h}");
        self.trace.push(crate::trace::Event::Text(text.into()));

        self.outputs_changed();
    }

    /// Places outputs in the logical space and the canvas, and reallocates
    /// the canvas when its size changed.
    pub(super) fn repack_outputs(&mut self) {
        outputs::place_in_row(&mut self.outputs);
        let (w, h) = outputs::pack(&mut self.outputs);

        if (w, h) != (self.w, self.h) {
            self.resize_canvas(w, h);
        }
    }

    fn resize_canvas(&mut self, w: i32, h: i32) {
        // Both read the old frame, so they run before it is replaced.
        self.import_first_buffer(false);
        self.restore_frame_image();
        self.stop_all_captures();

        self.w = w;
        self.h = h;
        self.frame = PixelStorage::output(w as usize * h as usize * 4);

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
        self.announce_scale();

        let bounds = self.bounds();
        self.dirty.add(bounds);

        for surface in &self.surfaces {
            self.backdrop.damage(surface.id, bounds, &mut self.dirty);
        }

        let areas: Vec<_> = self.outputs.iter().map(|output| output.canvas).collect();
        self.model.set_monitors(&areas);
        self.arrange();
    }
}
