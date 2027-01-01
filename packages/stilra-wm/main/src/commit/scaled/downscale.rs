//! GPU downscaling of native-scaled surfaces (`vk::Downscale`).
//!
//! A native-scaled surface normally keeps a buffer-size texture that the scene
//! samples at physical size. Downscaling keeps a physical-size target instead
//! and resamples each commit's damage into it. That pays only for large
//! savings and surfaces that commit rarely: each commit costs a resampling
//! pass and a transient source texture as large as its damage, so surfaces
//! committing every frame (games, video) and newly mapped surfaces keep the
//! buffer-size texture.
use crate::commit::dmabuf::sampled::surface::SampledSurfaceOps as _;
use crate::commit::lazy::LazyStateOps as _;
use crate::commit::lazy_leave::LazyLeaveStateOps as _;
use crate::commit::scaled::texture::ScaledTextureSurfaceOps as _;
use crate::scale::surface::Placement;
use crate::state::{State, Surface};
use wm_core::layout::Rect;

pub(crate) use wm_commit_model::downscale::margin;
use wm_commit_model::downscale::pays;

/// `Surface` operations of this module.
pub(crate) trait ScaledDownscaleSurfaceOps {
    /// Whether the texture is a downscale target of the native-scaled image.
    fn downscaled(&self) -> bool;

    /// Grows this commit's damage by the downscale margin.
    fn widen_downscale_damage(&mut self, bounds: Rect);
}

impl ScaledDownscaleSurfaceOps for Surface {
    #[inline]
    fn downscaled(&self) -> bool {
        self.scaling.downscale.active && self.native_scaled_image().is_some()
    }

    fn widen_downscale_damage(&mut self, bounds: Rect) {
        let Some(placement) = self.scaling.placement else {
            return;
        };
        let margin = margin((bounds.w, bounds.h), placement.physical);
        self.damage
            .project(|rect| rect.inset_by(-margin).clip(bounds));
    }
}

/// `State` operations of this module.
pub(crate) trait ScaledDownscaleStateOps {
    /// A complete native image that permits texture-only or compact snapshot storage.
    fn can_park_downscaled(&self, surface: &Surface, now: u64) -> bool;

    /// Before importing a buffer: keeps, enters or leaves downscaling. A kept
    /// downscale uploads its damage with the margin; a changed placement
    /// rebuilds the target from the whole buffer. Leaving drops a textured-only
    /// image: the attached buffer is imported whole.
    fn plan_downscale(
        &mut self,
        index: usize,
        buffer: (i32, i32),
        placement: Option<Placement>,
        changed: bool,
    );

    /// The physical target cannot give back the buffer-size image: forget the
    /// texture and import the next buffer whole.
    fn lose_downscale(&mut self, index: usize);
}

impl ScaledDownscaleStateOps for State {
    fn can_park_downscaled(&self, surface: &Surface, now: u64) -> bool {
        let (Some(image), Some(placement)) =
            (surface.native_scaled_image(), surface.scaling.placement)
        else {
            return false;
        };
        let buffer = (image.width, image.height);
        surface
            .scaling
            .downscale
            .can_park(buffer, placement.physical, now)
            // Never put this optional transfer on a wake-up input event,
            // workspace transition or login animation. No follow-up is armed.
            && !self.session.greeter
            && !self.session.lock.locked()
            && !self.session.idle.recent_input(now, 500_000_000)
            && !self.render.anim.active()
            && !self.render.anim.moving()
            && (surface.image.w, surface.image.h) == placement.physical
            && surface.scaling.downscale.snapshot_buffer.is_none()
            && !surface.scaling.resample
            && !placement.fractional()
            && placement.transform.is_normal()
            && placement.crop == (0, 0, image.width, image.height)
            && surface.native_pixels_held()
            && self.texture_gate_with_upload(surface, true) == 0
    }

    fn plan_downscale(
        &mut self,
        index: usize,
        buffer: (i32, i32),
        placement: Option<Placement>,
        changed: bool,
    ) {
        let want =
            placement.is_some_and(|placement| self.wants_downscale(index, buffer, placement));
        let surface = &mut self.surfaces[index];
        let was = surface.downscaled();
        surface.scaling.downscale.active = want;

        if !was {
            return;
        }
        let bounds = Rect::new(0, 0, buffer.0, buffer.1);
        if want && changed {
            surface.damage.add(bounds);
        } else if want {
            surface.widen_downscale_damage(bounds);
        } else if surface.image.upload.lazy {
            self.lose_downscale(index);
        }
    }

    fn lose_downscale(&mut self, index: usize) {
        self.drop_lazy(index);
        let surface = &mut self.surfaces[index];
        surface.image.upload.lost = true;
        surface.scaling.downscale.active = false;
    }
}

trait ScaledDownscaleStateLocal {
    /// Whether a commit placing `buffer` per `placement` should downscale on the GPU.
    fn wants_downscale(&mut self, index: usize, buffer: (i32, i32), placement: Placement) -> bool;
}

impl ScaledDownscaleStateLocal for State {
    fn wants_downscale(&mut self, index: usize, buffer: (i32, i32), placement: Placement) -> bool {
        let now = stilra_sys::time::monotonic_ns();
        let surface = &mut self.surfaces[index];
        let busy = surface.scaling.downscale.busy(now);
        surface.scaling.downscale.snapshot_buffer.is_none()
            && !busy
            && !placement.fractional()
            && !surface.captured
            && pays(buffer, placement.physical)
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
