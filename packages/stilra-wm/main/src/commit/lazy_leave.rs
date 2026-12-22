//! Leaving the textured-only state: reading the pixels back, or forgetting the texture.

use super::{PixelStorage, Rect, State, Surface};
use crate::profile::storage::{self, Read};
use wm_buffer::shm::Buffer;

impl Surface {
    pub(crate) fn install_downscale_snapshot(&mut self, pixels: PixelStorage) {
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

impl State {
    /// Rebuilds `Surface::pixels` from the texture and the commits not yet uploaded.
    pub(crate) fn materialize_pixels(&mut self, index: usize, cause: Read) {
        if let Some(mut gpu) = self.render.gpu.take() {
            self.materialize_from(index, &mut gpu, cause);
            self.render.gpu = Some(gpu);
        }
    }

    /// `materialize_pixels` while the renderer is out of `State` during composition.
    pub(crate) fn materialize_from(
        &mut self,
        index: usize,
        gpu: &mut crate::gpu::Renderer,
        cause: Read,
    ) {
        if !self.surfaces[index].image.upload.lazy {
            return;
        }

        let cause = if matches!(cause, Read::Capture)
            && stilra_trace::profile::enabled()
            && self.preview_reader(index)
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
        let pixels = gpu.take_pixels(id, bytes).unwrap_or_else(|error| {
            stilra_log::warn!("renderer", "cannot read back surface pixels: {error}");
            PixelStorage::new(bytes)
        });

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

    /// Leaves the textured-only state before `buffer` is copied the ordinary way.
    pub(super) fn leave_lazy(&mut self, index: usize, buffer: &Buffer, bounds: Rect) {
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

    /// The texture will be replaced: nothing to read back.
    pub(crate) fn drop_lazy(&mut self, index: usize) {
        let id = self.surfaces[index].id;

        if let Some(gpu) = &mut self.render.gpu {
            gpu.release_commits(id);
        }

        let surface = &mut self.surfaces[index];
        surface.image.upload.lazy = false;
        surface.image.upload.rows.discard();
        surface.forget_native_texture();
    }

    /// A non-SHM replacement reads the old pixels first. On a null attachment
    /// only an eligible close animation needs them, decided at unmap.
    pub(super) fn leave_lazy_for_other_buffer(&mut self, index: usize, shm: bool) {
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

#[cfg(feature = "unit-tests")]
mod tests {
    use wm_buffer::staged::Update;

    #[stilra_unit::test]
    fn detach_without_a_renderer_forgets_the_old_texture_hashes() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let surface = &mut state.surfaces[1];
        surface.mapped = true;
        surface.image.upload.lazy = true;
        surface.image.committed = true;
        surface.image.upload.rows.seed(vec![47, 42]);
        surface.staged.buffer = Update::Clear;
        state.apply_commit(1);
        let surface = &state.surfaces[1];
        assert!(!surface.mapped);
        assert!(surface.image.upload.rows.hashes().is_empty());
    }
}
