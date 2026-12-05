//! Changing the output size while running (nested host window resized).

use super::{PixelStorage, State};
use crate::render::Damage;
use wm_core::layout::Rect;

impl State {
    /// Moves the output to `w` x `h` pixels: reallocates the frame, damages
    /// everything, resends output state to clients and relayouts, so layer
    /// surfaces (panel, wallpaper) get their new size.
    ///
    /// Running captures end: their buffers have the old size. Only the nested
    /// backend calls this; KMS and GPU outputs keep their startup size.
    pub fn resize_output(&mut self, w: i32, h: i32) {
        if w <= 0 || h <= 0 || (w, h) == (self.w, self.h) {
            return;
        }

        // Both read the old frame, so they run before it is replaced.
        self.import_first_buffer(false);
        self.restore_frame_image();
        self.stop_all_captures();

        self.w = w;
        self.h = h;

        // Only single-output backends resize at runtime.
        self.outputs[0].canvas = Rect::new(0, 0, w, h);
        self.frame = PixelStorage::output(w as usize * h as usize * 4);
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

        let (logical_w, logical_h) = self.logical_size();
        let text = format!("output-size {w}x{h} logical {logical_w}x{logical_h}");
        self.trace.push(crate::trace::Event::Text(text.into()));

        self.announce_scale();

        let bounds = self.bounds();
        self.dirty.add(bounds);

        for surface in &self.surfaces {
            self.backdrop.damage(surface.id, bounds, &mut self.dirty);
        }

        self.arrange();
    }
}
