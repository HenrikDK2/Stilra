use super::Renderer;
use crate::state::Surface;

impl Renderer {
    pub fn damage(&mut self, surface: &Surface) {
        if surface.image_w <= 0 || surface.image_h <= 0 || surface.damage.is_empty() {
            return;
        }

        self.propagation.commit(surface);

        if surface.solid_pixel.is_some() {
            self.core.damage.remove(&surface.id);
            return;
        }

        if surface.native_scaled_image().is_none() {
            self.core.upload_damage(
                surface.id,
                (surface.image_w, surface.image_h),
                &surface.damage,
            );
        }
    }
}
