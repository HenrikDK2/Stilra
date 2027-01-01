use super::Renderer;
use crate::commit::scaled::gpu::ScaledGpuSurfaceOps as _;
use crate::state::Surface;

impl Renderer {
    pub fn damage(&mut self, surface: &Surface) {
        if surface.image.w <= 0 || surface.image.h <= 0 || surface.damage.is_empty() {
            return;
        }

        self.propagation.commit(surface);

        if surface.image.solid_pixel.is_some() {
            self.core.damage.remove(&surface.id);
            return;
        }

        if surface.native_scaled_image().is_none() {
            self.core.upload_damage(
                surface.id,
                (surface.image.w, surface.image.h),
                &surface.damage,
            );
        }
    }

    /// Marks `surface`'s full image for GPU upload without altering pending commit damage.
    pub fn damage_full(&mut self, surface: &Surface) {
        if surface.image.w <= 0 || surface.image.h <= 0 {
            return;
        }

        self.propagation.commit_full(surface);

        if surface.image.solid_pixel.is_some() {
            self.core.damage.remove(&surface.id);
            return;
        }

        if surface.native_scaled_image().is_none() {
            let mut damage = crate::render::Damage::new(surface.image.w, surface.image.h);
            damage.add(wm_core::layout::Rect::new(
                0,
                0,
                surface.image.w,
                surface.image.h,
            ));
            self.core
                .upload_damage(surface.id, (surface.image.w, surface.image.h), &damage);
        }
    }

    /// Drops cached filtered backdrops so the next frame refilters against updated shadows.
    pub fn clear_blur_caches(&mut self) {
        self.caches.clear();
    }
}
