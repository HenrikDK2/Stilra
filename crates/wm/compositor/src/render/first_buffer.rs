//! Import the first opaque attachment after layout, while the client still owns no write access.
use super::{State, visibility::FrameImage};
use crate::{handlers::Buffer, state::PixelStorage};
use wayland_server::Resource;
use wm_core::layout::Rect;

impl FrameImage {
    pub(super) fn alignment(self, width: i32, b: &Buffer) -> Option<(usize, usize)> {
        let r = self.visible;
        let stride = width as usize * 4;
        if r.w as usize * r.h as usize * 4 >= 1024 * 1024 && b.stride == stride {
            let src = b.offset
                + (r.y - self.buffer.y) as usize * b.stride
                + (r.x - self.buffer.x) as usize * 4;
            let dst = r.y as usize * stride + r.x as usize * 4;
            Some((dst, src))
        } else {
            None
        }
    }
}

impl State {
    /// A later commit needs a snapshot before changing the surface. At compose,
    /// an exposed opaque image can go straight into its final output rectangle.
    pub(crate) fn import_first_buffer(&mut self, compose: bool) -> bool {
        let Some((id, buffer)) = self.first_buffer.take() else {
            return false;
        };
        let direct = if compose {
            self.top_frame_image().filter(|image| image.id == id)
        } else {
            None
        };
        let mut painted = false;
        if let Some(s) = self.surfaces.iter_mut().find(|s| s.id == id && s.mapped) {
            let b = buffer.data::<Buffer>().expect("staged shm buffer");
            let full = Rect::new(0, 0, s.image_w, s.image_h);
            if let Some(image) = direct {
                if let Some((dst, src)) = image.alignment(self.w, b) {
                    self.frame.align_view(dst, src);
                }
                s.pixels = PixelStorage::packed(image.margin_bytes());
                if b.import(image, full, &mut self.frame, self.w, &mut s.pixels) {
                    self.frame_image = Some(image);
                    painted = true;
                } else {
                    s.pixels = PixelStorage::new(full.w as usize * full.h as usize * 4);
                    s.obj.post_error(0u32, "unreadable shm buffer");
                }
            } else {
                s.pixels = PixelStorage::new(full.w as usize * full.h as usize * 4);
                if !b.copy_damage(full, full.w as usize, true, &mut s.pixels, &mut [], &mut []) {
                    s.obj.post_error(0u32, "unreadable shm buffer");
                }
            }
        }
        if buffer.is_alive() {
            buffer.release();
        }
        painted
    }
}
