//! Surfaces whose Vulkan texture is the only copy of their pixels.
//!
//! A commit into an existing texture copies the client's damage straight into upload
//! staging and the surface keeps no `Surface::pixels`. Readers that need the pixels
//! call `materialize_pixels`, which reads the texture back.
use super::shm_copy::Prepared;
use super::{PixelStorage, Rect, State, Surface};
use crate::handlers::Buffer;
use wayland_server::Resource;

/// `Surface::diff_score` at or below which the row diff stays off for the surface.
pub(crate) const DIFF_OFF: i8 = -3;
/// Score after a failed diff: it counts up once per commit and retries above `DIFF_OFF`.
pub(crate) const DIFF_RETRY: i8 = -64;

/// Commits of one surface that may wait in staging before they merge into one copy.
const COMMIT_LIMIT: usize = 32;

/// Why a surface is not textured-only: bits of the `surface-lazy-gate` profile event.
pub(crate) mod gate {
    pub const NO_GPU: u32 = 1 << 0;
    pub const SIZE: u32 = 1 << 1;
    pub const ALPHA: u32 = 1 << 2;
    pub const BUFFER_TEN_BIT: u32 = 1 << 3;
    pub const HIDDEN: u32 = 1 << 4;
    pub const TEN_BIT: u32 = 1 << 5;
    pub const PIXELS_LOST: u32 = 1 << 6;
    pub const CAPTURED: u32 = 1 << 7;
    pub const RESAMPLE: u32 = 1 << 8;
    pub const SOLID: u32 = 1 << 9;
    pub const COLOR: u32 = 1 << 10;
    pub const HDR: u32 = 1 << 11;
    pub const HELD: u32 = 1 << 12;
    pub const DMABUF: u32 = 1 << 13;
    // 1 << 14 was NATIVE_SCALED: native-scaled images now take commits (`RESAMPLE`).
    // 1 << 15 was EFFECTS: the GPU blur samples the wallpaper texture, and the software
    // renderer's backdrop readers have no `gpu`, so no gate applies to background layers.
    pub const CAPTURE_BLOCKS: u32 = 1 << 17;
    pub const TEXTURE: u32 = 1 << 18;
    pub const DIFF: u32 = 1 << 19;
    pub const CORNERS: u32 = 1 << 20;
}

impl State {
    /// Whether this commit of `buffer` can bypass `Surface::pixels`.
    pub(super) fn lazy_commit_ok(&mut self, index: usize, buffer: &Buffer) -> bool {
        let mask = self.lazy_commit_gate(index, buffer);
        let surface = &mut self.surfaces[index];

        if surface.profile_lazy_gate != mask {
            surface.profile_lazy_gate = mask;
            crate::profile::surfaces::lazy_gate(surface.id, mask);
        }

        mask == 0
    }

    /// Whether a commit of `buffer` would apply to the texture if it applied now.
    /// Until then a native-scaled surface's image is the scaled one; its import
    /// (`begin_scaled_import`) compares the buffer with the buffer-size texture.
    pub(super) fn shm_copy_gate(&self, index: usize, buffer: &Buffer) -> bool {
        let surface = &self.surfaces[index];
        let image = surface
            .native_scaled_image()
            .map_or((surface.image_w, surface.image_h), |image| {
                (image.width, image.height)
            });
        let mask = self.lazy_commit_gate(index, buffer);

        let size = if (buffer.w, buffer.h) == image {
            gate::SIZE
        } else {
            0
        };

        mask & !size == 0
    }

    /// `gate` bits that block this commit of `buffer`; 0 when it can bypass pixels.
    fn lazy_commit_gate(&self, index: usize, buffer: &Buffer) -> u32 {
        let surface = &self.surfaces[index];
        let Some(gpu) = &self.gpu else {
            return gate::NO_GPU;
        };

        let checks = [
            (
                (buffer.w, buffer.h) != (surface.image_w, surface.image_h),
                gate::SIZE,
            ),
            (buffer.alpha != surface.alpha, gate::ALPHA),
            (buffer.ten_bit, gate::BUFFER_TEN_BIT),
        ];

        checks
            .iter()
            .fold(self.texture_gate(surface, gpu), |mask, (blocked, bit)| {
                mask | if *blocked { *bit } else { 0 }
            })
    }

    /// Whether the surface's texture can be its only copy: no reader of its pixels is
    /// active and the texture shows everything committed so far.
    fn texture_only_ok(&self, surface: &Surface, gpu: &crate::gpu::Renderer) -> bool {
        self.texture_gate(surface, gpu) == 0
    }

    /// `gate` bits for every reason the texture cannot be the surface's only copy.
    fn texture_gate(&self, surface: &Surface, gpu: &crate::gpu::Renderer) -> u32 {
        let shown = surface.rect.is_some() || surface.visual.is_some();
        // Firefox and GTK set the default sRGB description; it is what every
        // surface without one has, so only another description blocks.
        let color = *surface.current_color() != stilra_color::ColorDescription::default();
        let checks = [
            (!surface.mapped || !shown, gate::HIDDEN),
            (surface.ten_bit, gate::TEN_BIT),
            (surface.pixels_lost, gate::PIXELS_LOST),
            (surface.captured, gate::CAPTURED),
            // CPU resampling reads the buffer-size pixels; native sampling reads the texture.
            (surface.cpu_resampled(), gate::RESAMPLE),
            (surface.solid_pixel.is_some(), gate::SOLID),
            (color, gate::COLOR),
            (surface.hdr.is_some(), gate::HDR),
            (surface.held.is_some(), gate::HELD),
            (surface.dma.current.is_some(), gate::DMABUF),
            (surface.diff_score > 0, gate::DIFF),
            // Rounded-corner detection reads alpha pixels of windows and popups.
            (surface.alpha && surface.has_pixel_corners(), gate::CORNERS),
            (self.capture.blocks_direct(), gate::CAPTURE_BLOCKS),
            (!gpu.takes_commits(surface), gate::TEXTURE),
        ];

        checks.iter().fold(0, |mask, (blocked, bit)| {
            mask | if *blocked { *bit } else { 0 }
        })
    }

    /// After a frame uploaded every surface's damage, frees the CPU pixels of textured
    /// surfaces; later commits go to staging and readers read the texture back.
    pub(crate) fn release_uploaded_pixels(&mut self, gpu: &crate::gpu::Renderer) {
        for index in 0..self.surfaces.len() {
            let surface = &self.surfaces[index];
            let bytes = surface.image_w.max(0) as usize * surface.image_h.max(0) as usize * 4;
            let held = surface.native_pixels_held() || (bytes > 0 && surface.pixels.len() == bytes);

            if !surface.lazy && held && self.texture_only_ok(surface, gpu) {
                let surface = &mut self.surfaces[index];
                surface.pixels = PixelStorage::default();
                surface.solid_rows.iter_mut().for_each(|row| *row = None);
                surface.drop_native_pixels();
                surface.lazy = true;
            }
        }
    }

    /// Copies `buffer`'s damage into staging for the next frame's texture upload.
    /// Returns false when the shm buffer is unreadable.
    pub(super) fn commit_lazily(&mut self, index: usize, buffer: &Buffer, bounds: Rect) -> bool {
        let Some(gpu) = &mut self.gpu else {
            return false;
        };

        let surface = &mut self.surfaces[index];

        if !surface.lazy {
            surface.pixels = PixelStorage::default();
            surface.lazy = true;
        }

        // Rows go to the texture as copied; no row is known solid.
        surface.solid_rows.iter_mut().for_each(|row| *row = None);

        // A deferred commit may bring its rows, copied off the event loop.
        let prepared = self.applying_copy.take_if(|(id, _)| *id == surface.id);
        let prepared = prepared.map(|(_, ticket)| self.shm_copies.take(&ticket));

        if matches!(prepared, Some(Prepared::Superseded)) {
            // The newer commit applying next in this dispatch copies this damage.
            return true;
        }

        // No row diff: it would need the previous pixels, which only the texture holds.
        let mut damages = super::shm_copy::clipped(surface.damage.iter(), bounds);

        // Past the limit, one copy of the bounding area from this buffer replaces
        // every waiting commit: the buffer holds the newest pixels everywhere, and
        // sliding damage cannot grow the list without bound (SYS-03).
        let (waiting, extent) = gpu.commit_extent(surface.id);

        let unused = match prepared {
            Some(Prepared::Copied {
                damage,
                mut regions,
            }) if waiting + damages.len() <= COMMIT_LIMIT && damage == damages => {
                if regions.iter_mut().all(|(_, rows)| gpu.commit_owns(rows)) {
                    let mut copy = surface.commit_copy_span(bounds, 2);
                    super::shm::set_copied(
                        &mut copy,
                        damages.iter().map(super::shm::area_px).sum(),
                    );

                    for (rect, rows) in regions {
                        let _ = gpu.commit_attach(surface.id, rect, rows);
                    }

                    return true;
                }

                regions
            }
            // Damage or the waiting commits changed since the copy started.
            Some(Prepared::Copied { regions, .. } | Prepared::Inline(regions)) => regions,
            _ => Vec::new(),
        };

        for (_, rows) in unused {
            gpu.commit_return(surface.id, rows);
        }

        let mut copy = surface.commit_copy_span(bounds, 0);

        if waiting + damages.len() > COMMIT_LIMIT
            && let Some(merged) = damages.iter().copied().chain(extent).reduce(Rect::union)
        {
            gpu.discard_commits(surface.id);
            damages = vec![merged.clip(bounds)];
        }

        super::shm::set_copied(&mut copy, damages.iter().map(super::shm::area_px).sum());

        for damage in damages {
            let Ok(rows) = gpu.commit_rows(surface.id, damage) else {
                return false;
            };

            let row = damage.w as usize * 4;
            let source = buffer.offset + damage.y as usize * buffer.stride + damage.x as usize * 4;
            // Packed rows are read from the pool file (`preadv2`), so the client's
            // pages are never faulted into the compositor.
            let rows = rows
                .chunks_exact_mut(row)
                .map(|row| [row, Default::default(), Default::default()]);

            if !buffer
                .map
                .scatter_rows(&*buffer.file, source, buffer.stride, row, rows)
            {
                return false;
            }
        }

        true
    }

    /// Rebuilds `Surface::pixels` from the texture and the commits not yet uploaded.
    pub(crate) fn materialize_pixels(&mut self, index: usize) {
        if let Some(mut gpu) = self.gpu.take() {
            self.materialize_from(index, &mut gpu);
            self.gpu = Some(gpu);
        }
    }

    /// `materialize_pixels` while the renderer is out of `State` during composition.
    pub(crate) fn materialize_from(&mut self, index: usize, gpu: &mut crate::gpu::Renderer) {
        if !self.surfaces[index].lazy {
            return;
        }

        let surface = &self.surfaces[index];
        let id = surface.id;
        // A native-scaled texture holds the buffer-size image.
        let (width, height) = surface
            .native_scaled_image()
            .map_or((surface.image_w, surface.image_h), |image| {
                (image.width, image.height)
            });
        let bytes = width.max(0) as usize * height.max(0) as usize * 4;
        let mut pixels = PixelStorage::new(bytes);

        if let Err(error) = gpu.read_pixels(id, &mut pixels) {
            stilra_log::warn!("renderer", "cannot read back surface pixels: {error}");
        }

        // The pixels now hold those commits; the frame uploads them by damage.
        gpu.release_commits(id);

        let surface = &mut self.surfaces[index];
        surface.lazy = false;
        surface.solid_rows.iter_mut().for_each(|row| *row = None);
        surface.restore_pixels(pixels);
    }

    /// Leaves the textured-only state before `buffer` is copied the ordinary way.
    pub(super) fn leave_lazy(&mut self, index: usize, buffer: &Buffer) {
        let surface = &self.surfaces[index];

        if !surface.lazy {
            return;
        }

        let (max_w, max_h) = self.import_limit(index);
        let same = (buffer.w.min(max_w), buffer.h.min(max_h)) == (surface.image_w, surface.image_h)
            && buffer.alpha == surface.alpha
            && buffer.ten_bit == surface.ten_bit;

        if same {
            self.materialize_pixels(index);
        } else {
            self.drop_lazy(index);
        }
    }

    /// The texture will be replaced: nothing to read back.
    pub(crate) fn drop_lazy(&mut self, index: usize) {
        let id = self.surfaces[index].id;

        if let Some(gpu) = &mut self.gpu {
            gpu.release_commits(id);
        }

        let surface = &mut self.surfaces[index];
        surface.lazy = false;
        surface.forget_native_texture();
    }

    /// A commit that is not an shm buffer reads the pixels first, or just forgets
    /// the texture when the surface unmaps.
    pub(super) fn leave_lazy_for_other_buffer(&mut self, index: usize, shm: bool) {
        let s = &self.surfaces[index];

        if s.lazy && !shm && !s.pending.is_preserved() {
            // A closing window keeps its last pixels for the close animation.
            if s.pending.as_set().is_some() || s.mapped {
                self.materialize_pixels(index);
            } else {
                self.drop_lazy(index);
            }
        }
    }

    /// Imports `buffer` through staging when it can; otherwise leaves the textured-only
    /// state so the ordinary copy has its pixels.
    pub(super) fn import_without_pixels(
        &mut self,
        index: usize,
        buffer: &Buffer,
        plain: bool,
        retain: bool,
    ) -> Option<bool> {
        if !retain && plain && self.lazy_commit_ok(index, buffer) {
            return Some(self.import_shm_lazily(index, buffer));
        }

        self.leave_lazy(index, buffer);
        None
    }

    /// Commit of `buffer` that bypasses `Surface::pixels`; see `lazy_commit_ok`.
    pub(super) fn import_shm_lazily(&mut self, index: usize, buffer: &Buffer) -> bool {
        let bounds = Rect::new(0, 0, buffer.w, buffer.h);
        self.surfaces[index].set_shm_image(bounds, buffer);

        if self.commit_lazily(index, buffer, bounds) {
            return true;
        }

        self.surfaces[index]
            .obj
            .post_error(0u32, "unreadable shm buffer");

        false
    }

    /// The renderer lost its textures: lazy surfaces repaint from their next commit. The
    /// compositor holds no other copy, so each client is sent its current configure again
    /// (same size, new serial): the Stilra clients repaint on any configure, other clients
    /// only if their toolkit does, else when they next commit.
    pub(crate) fn forget_lazy_pixels(&mut self) {
        let mut asked = false;

        for surface in &mut self.surfaces {
            if surface.lazy {
                let bytes = surface.image_w.max(0) as usize * surface.image_h.max(0) as usize * 4;
                surface.lazy = false;
                surface.pixels_lost = true;
                surface.pixels = PixelStorage::new(bytes);
                surface.forget_native_texture();
                asked |= surface.request_repaint(&mut self.serial);
            }
        }

        if asked {
            self.flush_configures();
        }
    }
}
