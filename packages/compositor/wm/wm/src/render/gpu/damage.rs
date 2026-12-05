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

        let size = (surface.image_w, surface.image_h);
        let entry = self
            .damage
            .entry(surface.id)
            .or_insert_with(|| (size, Damage::new(size.0, size.1)));
        if entry.0 != size {
            *entry = (size, Damage::new(size.0, size.1));
        }

        for r in surface.damage.iter() {
            entry.1.add(r);
        }
    }
}
