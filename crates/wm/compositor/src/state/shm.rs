use super::{Buffer, PixelStorage, Rect, State, WlBuffer};
use crate::render::visibility::FrameImage;
use wayland_server::Resource;

impl State {
    pub(super) fn import_shm(
        &mut self,
        index: usize,
        resource: &WlBuffer,
        buffer: &Buffer,
        direct: Option<FrameImage>,
    ) -> bool {
        let surface = &mut self.surfaces[index];
        let width = buffer.w.min(self.w);
        let height = buffer.h.min(self.h);
        let bounds = Rect::new(0, 0, width, height);
        let new_image = !surface.mapped
            || width != surface.image_w
            || height != surface.image_h
            || buffer.alpha != surface.alpha
            || buffer.ten_bit != surface.ten_bit;

        if new_image {
            if let Some(rect) = surface.rect {
                self.dirty.add(rect);
            }
            surface.damage.clear();
            surface.damage.add(bounds);
        }

        // Initial layout decides which pixels can go straight into the output frame.
        let defer = !surface.mapped
            && !buffer.alpha
            && !buffer.ten_bit
            && surface.color.is_none()
            && surface.hdr.is_none()
            && !self.effects_enabled
            && !self.hdr_active
            && self.banner.is_none()
            && self.frame_image.is_none();
        let image_bytes = width as usize * height as usize * 4;
        if !defer && direct.is_none() && surface.pixels.len() != image_bytes {
            surface.pixels = PixelStorage::new(image_bytes);
        }
        if new_image && buffer.alpha {
            let scratch_bytes = width as usize * height.min(16) as usize * 4;
            if self.row_scratch.len() < scratch_bytes {
                self.row_scratch = PixelStorage::new(scratch_bytes);
            }
        }

        surface
            .solid_rows
            .resize(if buffer.alpha { height as usize } else { 0 }, None);
        surface.image_w = width;
        surface.image_h = height;
        surface.alpha = buffer.alpha;
        surface.ten_bit = buffer.ten_bit;

        if defer {
            self.first_buffer = Some((surface.id, resource.clone()));
            return true;
        }

        for damage in surface.damage.iter() {
            let damage = damage.clip(bounds);
            if damage.w == 0 || damage.h == 0 {
                continue;
            }

            let readable = if let Some(image) = direct {
                buffer.import(image, damage, &mut self.frame, self.w, &mut surface.pixels)
            } else {
                buffer.copy_damage(
                    damage,
                    width as usize,
                    new_image,
                    &mut surface.pixels,
                    &mut surface.solid_rows,
                    &mut self.row_scratch,
                )
            };
            if !readable {
                if let Some(image) = direct {
                    self.dirty.add(image.visible);
                }
                surface.obj.post_error(0u32, "unreadable shm buffer");
                return false;
            }
        }
        true
    }
}
