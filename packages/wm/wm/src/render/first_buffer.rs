//! Import the first opaque attachment after layout and before sending wl_buffer.release.
use super::{State, visibility::FrameImage};
use crate::{handlers::Buffer, state::PixelStorage};
use wayland_server::Resource;
use wm_core::layout::Rect;

impl FrameImage {
    pub(super) fn alignment(self, output_width: i32, buffer: &Buffer) -> Option<(usize, usize)> {
        let visible = self.visible;
        let stride = output_width as usize * 4;

        if visible.w as usize * visible.h as usize * 4 < 1024 * 1024 || buffer.stride != stride {
            return None;
        }

        let source = buffer.offset
            + (visible.y - self.buffer.y) as usize * buffer.stride
            + (visible.x - self.buffer.x) as usize * 4;
        let destination = visible.y as usize * stride + visible.x as usize * 4;

        Some((destination, source))
    }
}

impl State {
    pub(super) fn reclaim_exposed_image(&mut self) {
        if self.frame_image.is_some() {
            return;
        }

        let Some(image) = self.top_frame_image() else {
            return;
        };

        let covers_output = image.visible == self.bounds() && image.buffer == image.visible;

        let surface = self
            .surfaces
            .iter_mut()
            .find(|surface| surface.id == image.id)
            .unwrap();

        // Dma-buf commits import into the surface pixels, never into the frame, so freeing
        // them would cost a fresh allocation and a frame copy per commit.
        let imports_into_frame = surface.dma.current.is_none();

        if imports_into_frame && covers_output {
            surface.pixels = PixelStorage::default();
            self.frame_image = Some(image);
        }
    }

    /// A later commit needs a snapshot before changing the surface. At compose,
    /// an exposed opaque image can go straight into its final output rectangle.
    pub(crate) fn import_first_buffer(&mut self, compose: bool) -> Option<Rect> {
        let (id, buffer) = self.first_buffer.take()?;

        let direct = if compose {
            self.top_frame_image().filter(|image| image.id == id)
        } else {
            None
        };

        if direct.is_some() {
            self.restore_frame_image();
        }

        let mut painted = None;

        if let Some(surface) = self
            .surfaces
            .iter_mut()
            .find(|surface| surface.id == id && surface.mapped)
        {
            let attachment = buffer.shm();
            let full = Rect::new(0, 0, surface.image_w, surface.image_h);

            if let Some(image) = direct {
                if let Some((dst, src)) = image.alignment(self.w, attachment) {
                    self.frame.align_view(dst, src);
                }

                surface.pixels = PixelStorage::new(image.margin_bytes());

                if attachment.import(image, full, &mut self.frame, self.w, &mut surface.pixels) {
                    self.frame_image = Some(image);
                    painted = Some(image.visible);
                } else {
                    surface.pixels = PixelStorage::new(full.w as usize * full.h as usize * 4);
                    surface.obj.post_error(0u32, "unreadable shm buffer");
                }
            } else {
                surface.pixels = PixelStorage::new(full.w as usize * full.h as usize * 4);

                if !attachment.copy_damage(
                    full,
                    full.w as usize,
                    true,
                    &mut surface.pixels,
                    &mut [],
                    &mut [],
                ) {
                    surface.obj.post_error(0u32, "unreadable shm buffer");
                }
            }

            attachment.map.discard_resident_pages();
        }

        painted
    }
}
