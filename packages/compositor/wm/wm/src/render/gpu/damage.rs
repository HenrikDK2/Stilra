use super::Renderer;
use crate::{render::Damage, state::Surface};

impl Renderer {
    pub fn damage(&mut self, surface: &Surface) {
        if surface.image_w <= 0 || surface.image_h <= 0 || surface.damage.is_empty() {
            return;
        }

        self.propagation.commit(surface);

        if surface.solid_pixel.is_some() {
            self.damage.remove(&surface.id);
            return;
        }

        if surface.native_scaled_image().is_none() {
            self.upload_damage(
                surface.id,
                (surface.image_w, surface.image_h),
                &surface.damage,
            );
        }
    }

    pub(crate) fn upload_damage(&mut self, id: u32, size: (i32, i32), damage: &Damage) {
        if damage.is_empty() {
            return;
        }

        let entry = self
            .damage
            .entry(id)
            .or_insert_with(|| (size, Damage::new(size.0, size.1)));
        if entry.0 != size {
            *entry = (size, Damage::new(size.0, size.1));
        }

        for r in damage.iter() {
            entry.1.add(r);
        }
    }
}
