//! Records committed damage for the renderer: its upload damage and what propagation spreads.
use crate::commit::dmabuf::sampled::surface::SampledSurfaceOps as _;
use crate::gpu::Renderer;
use crate::state::Surface;
use wm_gpu::visible;
use wm_gpu_model::propagation::Propagation;

/// Tracking of committed changes in `Propagation`.
pub(crate) trait PropagationCommit {
    /// Records the committed damage of `surface`.
    fn commit(&mut self, surface: &Surface);
    /// Records a full-surface pixel change without reading pending commit damage.
    fn commit_full(&mut self, surface: &Surface);
}

impl PropagationCommit for Propagation {
    fn commit(&mut self, surface: &Surface) {
        if surface.rect.is_none() {
            if surface.damage.is_empty() {
                return;
            }
            if let Err(index) = self.unplaced.binary_search(&surface.id) {
                self.unplaced.insert(index, surface.id);
            }
            return;
        }

        crate::render::animated::project_damage(surface, |rect| {
            self.changes.push((surface.id, rect));
        });
    }

    fn commit_full(&mut self, surface: &Surface) {
        if let Some(place) = crate::render::animated::Placement::of(surface) {
            let area = place.image.clip(place.content.clip(place.tile));
            if visible(area) {
                self.changes.push((surface.id, area));
            }
        } else if let Err(index) = self.unplaced.binary_search(&surface.id) {
            self.unplaced.insert(index, surface.id);
        }
    }
}

/// Gpu damage behaviour of the renderer.
pub trait GpuDamageRenderer {
    fn damage(&mut self, surface: &Surface);
    /// Marks `surface`'s full image for GPU upload without altering pending commit damage.
    fn damage_full(&mut self, surface: &Surface);
    /// Drops cached filtered backdrops so the next frame refilters against updated shadows.
    fn clear_blur_caches(&mut self);
}

impl GpuDamageRenderer for Renderer {
    fn damage(&mut self, surface: &Surface) {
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

    fn damage_full(&mut self, surface: &Surface) {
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

    #[inline]
    fn clear_blur_caches(&mut self) {
        self.caches.clear();
    }
}
