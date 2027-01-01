//! Leaving the textured-only state: reading the pixels back, or forgetting the texture.
use wm_commit_dmabuf::sampled_surface::SampledSurfaceOps;
use wm_state::root_of;

use super::{PixelStorage, Rect, State, Surface};
use crate::scaled::downscale::{ScaledDownscaleStateOps as _, ScaledDownscaleSurfaceOps as _};
use crate::scaled::texture::ScaledTextureSurfaceOps as _;
use crate::shm_restore::{ShmRestoreStateOps as _, ShmRestoreSurfaceOps as _};
use wm_buffer::shm::Buffer;
use wm_commit_intake::configure::ArrangeConfigureState as _;
use wm_commit_intake::lazy_renderer::GpuLazyRenderer;
use wm_ops_base::profile::storage::{
    Read, {self},
};

/// `Surface` operations of this module.
pub trait LazyLeaveSurfaceOps {
    fn install_downscale_snapshot(&mut self, pixels: PixelStorage);
}

impl LazyLeaveSurfaceOps for Surface {
    fn install_downscale_snapshot(&mut self, pixels: PixelStorage) {
        self.keep_source_rows();
        self.image.upload.rows.discard();
        self.scaling.placement = None;
        self.scaling.downscale.snapshot_buffer = self
            .native_scaled_image()
            .map(|image| (image.width, image.height));
        self.scaling.other = None;
        self.scaling.gpu_pixels = None;
        self.scaling.downscale.active = false;
        let rows = if self.image.alpha {
            self.image.h.max(0) as usize
        } else {
            0
        };
        self.image.solid_rows.clear();
        self.image.solid_rows.resize(rows, None);
        self.image.pixels = pixels;
    }
}

/// `State` operations of this module.
pub trait LazyLeaveStateOps {
    /// Rebuilds `Surface::pixels` from the texture and the commits not yet uploaded.
    fn materialize_pixels(&mut self, index: usize, cause: Read);

    /// `materialize_pixels` while the renderer is out of `State` during composition.
    fn materialize_from(&mut self, index: usize, gpu: &mut wm_state::GpuRenderer, cause: Read);

    /// Leaves the textured-only state before `buffer` is copied the ordinary way.
    fn leave_lazy(&mut self, index: usize, buffer: &Buffer, bounds: Rect);

    /// The texture will be replaced: nothing to read back.
    fn drop_lazy(&mut self, index: usize);

    /// A non-SHM replacement reads the old pixels first. On a null attachment
    /// only an eligible close animation needs them, decided at unmap.
    fn leave_lazy_for_other_buffer(&mut self, index: usize, shm: bool);
}

impl LazyLeaveStateOps for State {
    fn materialize_pixels(&mut self, index: usize, cause: Read) {
        if let Some(mut gpu) = self.render.gpu.take() {
            self.materialize_from(index, &mut gpu, cause);
            self.render.gpu = Some(gpu);
        }
    }

    fn materialize_from(&mut self, index: usize, gpu: &mut wm_state::GpuRenderer, cause: Read) {
        if !self.surfaces[index].image.upload.lazy {
            return;
        }

        let cause = if matches!(cause, Read::Capture)
            && stilra_trace::profile::enabled()
            && preview_reader(self, index)
        {
            Read::Preview
        } else {
            cause
        };
        let surface = &self.surfaces[index];
        // Mid-import, a downscale target matches neither image.
        if surface.scaling.downscale.active && surface.native_scaled_image().is_none() {
            self.lose_downscale(index);
            return;
        }
        let _read = storage::read(surface, self.clock.seq, cause);
        let id = surface.id;
        let downscaled = surface.downscaled();
        // A native-scaled texture holds the buffer-size image; a downscale target the physical.
        let (width, height) = surface
            .native_scaled_image()
            .filter(|_| !downscaled)
            .map_or((surface.image.w, surface.image.h), |image| {
                (image.width, image.height)
            });
        let bytes = width.max(0) as usize * height.max(0) as usize * 4;
        let pixels = match gpu.take_pixels(id, bytes) {
            Ok(pixels) => pixels,
            Err(error) => {
                stilra_log::warn!(
                    "renderer",
                    surface = id,
                    "cannot read back surface pixels: {error}"
                );
                gpu.release_commits(id);
                if self.restore_missing_lazy_pixels(index) {
                    self.flush_configures();
                }

                return;
            }
        };

        let surface = &mut self.surfaces[index];
        surface.image.upload.lazy = false;
        if downscaled {
            // The physical image becomes the surface's own; the next buffer imports whole.
            surface.install_downscale_snapshot(pixels);
        } else {
            surface.keep_source_rows();
            surface.image.upload.rows.discard();
            surface.image.solid_rows.fill(None);
            surface.restore_pixels(pixels);
        }
        storage::backing(surface, storage::Change::Restore);
    }

    fn leave_lazy(&mut self, index: usize, buffer: &Buffer, bounds: Rect) {
        let surface = &self.surfaces[index];

        if !surface.image.upload.lazy {
            return;
        }
        if surface.scaling.downscale.active {
            self.lose_downscale(index);
            return;
        }

        let same = (bounds.w, bounds.h) == (surface.image.w, surface.image.h)
            && buffer.alpha == surface.image.alpha
            && buffer.ten_bit == surface.image.ten_bit;

        if same {
            self.materialize_pixels(index, Read::Shm);
        } else {
            self.drop_lazy(index);
        }
    }

    fn drop_lazy(&mut self, index: usize) {
        let id = self.surfaces[index].id;

        if let Some(gpu) = &mut self.render.gpu {
            gpu.release_commits(id);
        }

        let surface = &mut self.surfaces[index];
        surface.image.upload.lazy = false;
        surface.image.upload.rows.discard();
        surface.forget_native_texture();
    }

    fn leave_lazy_for_other_buffer(&mut self, index: usize, shm: bool) {
        let s = &mut self.surfaces[index];

        if shm || s.staged.buffer.is_preserved() {
            return;
        }

        s.image.upload.source = None;

        if s.image.upload.lazy && s.staged.buffer.as_set().is_some() {
            self.materialize_pixels(index, Read::Replacement);
        }
    }
}

/// Index of the toplevel at the root of surface `index`'s subsurface and popup tree.
// perf-ok: one walk for one surface; loops use `root_in`.
/// Whether a preview stream reads the window that surface `index` is part of.
#[inline]
fn preview_reader(state: &State, index: usize) -> bool {
    root_of(&state.surfaces, index).is_some_and(|root| {
        state.capture.streams.iter().any(|s| {
            s.purpose == wm_capture_model::stream::Purpose::Preview
                && s.window.as_ref().is_some_and(|w| {
                    w.shows(state.surfaces[root].id, state.surfaces[root].map_generation)
                })
        })
    })
}
