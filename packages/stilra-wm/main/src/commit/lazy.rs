//! Surfaces whose Vulkan texture is the only copy of their pixels.
//!
//! A commit into an existing texture copies the client's damage straight into upload
//! staging and the surface keeps no `Surface::pixels`. Readers that need the pixels
//! call `materialize_pixels`, which reads the texture back.
use super::{Damage, PixelStorage, Rect, State, Surface};
use crate::render::direct::DirectPresent;
use wayland_server::Resource;
use wm_buffer::shm::Buffer;
use wm_buffer::shm::{
    copies::{Prepared, clipped_rects},
    rows::PendingRows,
};

/// Commits of one surface that may wait in staging before they merge into one copy.
const COMMIT_LIMIT: usize = 32;

use crate::commit::color::ColorSurfaceOps as _;
use crate::commit::lazy_leave::LazyLeaveStateOps as _;
use crate::commit::scaled::downscale::ScaledDownscaleSurfaceOps as _;
use crate::commit::scaled::gpu::ScaledGpuSurfaceOps as _;
use crate::commit::scaled::texture::ScaledTextureSurfaceOps as _;
use crate::commit::shm::ShmStateOps as _;
use crate::commit::shm::ShmSurfaceOps as _;
use crate::commit::shm_gpu::ShmGpuStateOps as _;
use crate::commit::shm_restore::ShmRestoreStateOps as _;
/// Why a surface is not textured-only: bits of the `surface-lazy-gate` profile event.
pub(crate) use wm_commit_model::gate;

/// Take the prepared vector when possible. Only an exact match within the
/// staging limit lets the commit use the worker's rows or hashes.
fn take_damage(
    current: &Damage,
    bounds: Rect,
    waiting: usize,
    prepared: Option<&mut Prepared<stilra_sys_vulkan::vk::Canvas>>,
) -> (Vec<Rect>, bool) {
    let clipped = || clipped_rects(current.iter(), bounds);
    let Some(Prepared::Copied { damage, .. } | Prepared::Hashed { damage, .. }) = prepared else {
        return (clipped().collect(), false);
    };

    let mut damage = std::mem::take(damage);
    if waiting + damage.len() <= COMMIT_LIMIT && clipped().eq(damage.iter().copied()) {
        return (damage, true);
    }

    damage.clear();
    damage.extend(clipped());
    (damage, false)
}

/// Stage every inline rectangle through the operation's one lazily selected view.
fn copy_inline_damage<'a>(
    gpu: &mut crate::gpu::Renderer,
    id: u32,
    buffer: &Buffer,
    damages: Vec<Rect>,
    mut read: impl FnMut() -> Option<&'a stilra_sys::memory::Mapping>,
) -> bool {
    for damage in damages {
        let Ok(rows) = gpu.commit_rows(id, damage) else {
            return false;
        };

        let row = damage.w as usize * 4;
        let source = buffer.offset + damage.y as usize * buffer.stride + damage.x as usize * 4;
        let Some(map) = read() else { return false };
        if !wm_buffer::shm::packed::copy_mapping(
            map,
            &buffer.file,
            source,
            buffer.stride,
            row,
            rows,
        ) {
            return false;
        }
    }

    true
}

/// `Surface` operations of this module.
pub(super) trait LazySurfaceOps {
    /// Texture-only commits never produce row overrides. Retain the sized
    /// table for CPU fallback, but invalidate it only on transition.
    fn enter_lazy(&mut self);
}

impl LazySurfaceOps for Surface {
    fn enter_lazy(&mut self) {
        if !self.image.upload.lazy {
            self.image.pixels = PixelStorage::default();
            self.image.solid_rows.fill(None);
            self.image.upload.lazy = true;
            self.image.upload.rows.discard();
        }
    }
}

/// `State` operations of this module.
pub(crate) trait LazyStateOps {
    /// Whether this commit of `buffer` can bypass `Surface::pixels`.
    fn lazy_commit_ok(&mut self, index: usize, buffer: &Buffer, bounds: Rect) -> bool;

    /// Whether a commit of `buffer` would apply to the texture if it applied now.
    /// Until then a native-scaled surface's image is the scaled one; its import
    /// (`begin_scaled_import`) compares the buffer with the buffer-size texture.
    fn shm_copy_gate(&self, index: usize, buffer: &Buffer) -> bool;

    fn texture_gate_with_upload(&self, surface: &Surface, uploaded: bool) -> u32;

    /// After a frame uploaded every surface's damage, frees the CPU pixels of textured
    /// surfaces; later commits go to staging and readers read the texture back.
    fn release_uploaded_pixels(&mut self, gpu: &crate::gpu::Renderer);

    /// Copies `buffer`'s damage into staging for the next frame's texture upload.
    /// Returns false when the shm buffer is unreadable.
    fn commit_lazily(&mut self, index: usize, buffer: &Buffer, bounds: Rect) -> bool;

    /// Commit only the imported extent. Source rows still use the client's stride.
    fn import_shm_lazily(&mut self, index: usize, attachment: &DirectPresent, bounds: Rect)
    -> bool;

    /// The renderer lost its textures. A lazy surface reads its image again from the
    /// client buffer of its last commit, kept for this (`shm_restore`). Otherwise
    /// the compositor has no copy: the client is sent its current configure again (same
    /// size, new serial); the Stilra clients repaint on any configure, other clients only
    /// if their toolkit does, else when they next commit.
    fn forget_lazy_pixels(&mut self);
}

impl LazyStateOps for State {
    fn lazy_commit_ok(&mut self, index: usize, buffer: &Buffer, bounds: Rect) -> bool {
        let mask = self.lazy_commit_gate(index, buffer, (bounds.w, bounds.h));
        let surface = &mut self.surfaces[index];

        if surface.trace.lazy_gate != mask {
            surface.trace.lazy_gate = mask;
            crate::profile::surfaces::lazy_gate(surface.id, mask);
        }

        mask == 0
    }

    fn shm_copy_gate(&self, index: usize, buffer: &Buffer) -> bool {
        let surface = &self.surfaces[index];
        let image = surface
            .native_scaled_image()
            .map_or((surface.image.w, surface.image.h), |image| {
                (image.width, image.height)
            });
        let mask = self.lazy_commit_gate(index, buffer, (buffer.w, buffer.h));
        let size = if (buffer.w, buffer.h) == image {
            gate::SIZE
        } else {
            0
        };

        mask & !size == 0
    }

    fn texture_gate_with_upload(&self, surface: &Surface, uploaded: bool) -> u32 {
        let shown = surface.rect.is_some() || surface.visual.is_some();
        // PERF: A hidden mapped surface whose GPU texture already holds all committed
        // pixels (`uploaded == true`) has no deferred software damage, so allow
        // `release_uploaded_pixels` to drop its parked CPU / `scaling.other.pixels`
        // buffer instead of pinning 40+ MiB across workspaces.
        // Firefox and GTK set the default sRGB description; it is what every
        // surface without one has, so only another description blocks.
        let color = *surface.current_color() != stilra_color::ColorDescription::default();
        let checks = [
            // A hidden surface that is already textured-only or has no un-uploaded
            // software damage can drop its CPU pixels: the frame uploads its future
            // commits (`gpu::compose`) and readers read the texture back. One with
            // un-uploaded pixels keeps them until it shows.
            (
                !surface.mapped || (!shown && !surface.image.upload.lazy && !uploaded),
                gate::HIDDEN,
            ),
            (surface.image.ten_bit, gate::TEN_BIT),
            (surface.image.upload.lost, gate::PIXELS_LOST),
            (surface.captured, gate::CAPTURED),
            // CPU resampling reads the buffer-size pixels; native sampling reads the texture.
            (surface.cpu_resampled(), gate::RESAMPLE),
            (surface.image.solid_pixel.is_some(), gate::SOLID),
            (color, gate::COLOR),
            (surface.image.hdr.is_some(), gate::HDR),
            (surface.held.is_some(), gate::HELD),
            (surface.dma.current.is_some(), gate::DMABUF),
            // Rounded-corner detection reads alpha pixels of windows and popups; it follows
            // the client buffer's corner blocks (`corner_key`) unless a transform hides them.
            (
                surface.image.alpha
                    && surface.has_pixel_corners()
                    && !surface.corner_key_supported(),
                gate::CORNERS,
            ),
            (
                self.render.gpu.is_none() && self.capture.blocks_lazy(),
                gate::CAPTURE_BLOCKS,
            ),
            (!uploaded, gate::TEXTURE),
        ];

        checks.iter().fold(0, |mask, (blocked, bit)| {
            mask | if *blocked { *bit } else { 0 }
        })
    }

    #[inline]
    fn release_uploaded_pixels(&mut self, gpu: &crate::gpu::Renderer) {
        self.release_uploaded_pixels_with(|surface| gpu.takes_commits(surface));
    }

    fn commit_lazily(&mut self, index: usize, buffer: &Buffer, bounds: Rect) -> bool {
        let Some(gpu) = &mut self.render.gpu else {
            return false;
        };

        let surface = &mut self.surfaces[index];

        surface.enter_lazy();

        // A surface whose diff failed tries again later: its content can change character.
        surface.image.upload.rows.retry();

        // A deferred commit may bring its rows, copied off the event loop.
        let prepared = self.shm.applying.take_if(|(id, _)| *id == surface.id);
        let mut prepared = prepared.map(|(_, ticket)| self.shm.copies.take(&ticket));

        if matches!(prepared, Some(Prepared::Superseded)) {
            // The newer commit applying next in this dispatch copies this damage.
            return true;
        }

        // Past the limit, one copy of the bounding area from this buffer replaces
        // every waiting commit: the buffer holds the newest pixels everywhere, and
        // sliding damage cannot grow the list without bound (SYS-03).
        let (waiting, extent) = gpu.commit_extent(surface.id);
        let (mut damages, matches) =
            take_damage(&surface.damage, bounds, waiting, prepared.as_mut());

        let (unused, pending) = match prepared {
            Some(Prepared::Hashed { regions, diff, .. }) if matches => {
                (regions, PendingRows::Hashed(diff))
            }
            Some(Prepared::Copied {
                mut regions, diff, ..
            }) if matches => {
                if regions.is_empty() && diff.is_none() {
                    // PERF: A coalesced burst commit queued behind an in-flight copy/hash
                    // skipped speculative staging and stale-epoch hashing; diff once
                    // inline against the fresh row table here.
                    (regions, PendingRows::Inline)
                } else {
                    surface.image.upload.rows.copied(diff);

                    // A hash-only job brought no rows: the damage copies below.
                    if gpu.commit_prepared(surface.id, &mut regions) {
                        let mut copy = surface.commit_copy_span(bounds, 2);
                        super::shm::set_copied(
                            &mut copy,
                            damages.iter().map(super::shm::area_px).sum(),
                        );

                        self.discard_large_shm(index, buffer);
                        return true;
                    }

                    (regions, PendingRows::Copied)
                }
            }
            // Damage or the waiting commits changed since the copy started.
            Some(
                Prepared::Copied { regions, .. }
                | Prepared::Hashed { regions, .. }
                | Prepared::Inline(regions),
            ) => (regions, PendingRows::Inline),
            Some(Prepared::Pixels { .. } | Prepared::Superseded) | None => {
                (Vec::new(), PendingRows::Inline)
            }
        };

        for (_, rows) in unused {
            gpu.commit_return(surface.id, rows);
        }

        let mapping = std::cell::OnceCell::new();
        let read = || {
            mapping
                .get_or_init(|| buffer.read_mapping())
                .as_ref()
                .ok()
                .map(|map| &***map)
        };
        let Ok(bands) = surface
            .image
            .upload
            .rows
            .bands(pending, &damages, bounds, buffer, read)
        else {
            return false;
        };

        // The rows that changed are this commit's damage, for the copy and the scene.
        if let Some(bands) = bands {
            surface.damage.clear();
            bands.iter().for_each(|band| surface.damage.add(*band));
            damages = bands;
            // The downscale pass needs the texels around each changed row.
            if surface.scaling.downscale.active {
                surface.widen_downscale_damage(bounds);
                damages = surface.damage.iter().collect();
            }
        }

        let mut copy = surface.commit_copy_span(bounds, 0);

        if waiting + damages.len() > COMMIT_LIMIT
            && let Some(merged) = damages.iter().copied().chain(extent).reduce(Rect::union)
        {
            gpu.discard_commits(surface.id);
            damages = vec![merged.clip(bounds)];
        }

        super::shm::set_copied(&mut copy, damages.iter().map(super::shm::area_px).sum());

        let copied = copy_inline_damage(gpu, surface.id, buffer, damages, read);

        if copied {
            self.discard_large_shm(index, buffer);
        }

        copied
    }

    fn import_shm_lazily(
        &mut self,
        index: usize,
        attachment: &DirectPresent,
        bounds: Rect,
    ) -> bool {
        let buffer = attachment.shm();
        self.surfaces[index].set_shm_image(bounds, buffer);

        // The GPU copies the damage from the client's pages when it can.
        match self.commit_from_client_pages(index, attachment, bounds) {
            Ok(true) => return true,
            Ok(false) if self.commit_lazily(index, buffer, bounds) => return true,
            Ok(false) => {}
            Err(error) => {
                stilra_log::warn!("renderer", "stage held SHM damage before commit: {error}");
                self.drop_lazy(index);
                self.surfaces[index].image.upload.lost = true;
                return self.import_shm_image(index, attachment, false);
            }
        }

        self.surfaces[index]
            .obj
            .post_error(0u32, "unreadable shm buffer");

        false
    }

    fn forget_lazy_pixels(&mut self) {
        let mut asked = false;

        for index in 0..self.surfaces.len() {
            if self.surfaces[index].image.upload.lazy {
                asked |= self.restore_missing_lazy_pixels(index);
            }
        }

        if asked {
            self.flush_configures();
        }
    }
}

trait LazyStateLocal {
    /// `gate` bits that block this commit of `buffer`; 0 when it can bypass pixels.
    fn lazy_commit_gate(&self, index: usize, buffer: &Buffer, size: (i32, i32)) -> u32;

    /// `gate` bits for every reason the texture cannot be the surface's only copy.
    fn texture_gate(&self, surface: &Surface, gpu: &crate::gpu::Renderer) -> u32;

    fn release_uploaded_pixels_with(&mut self, uploaded: impl Fn(&Surface) -> bool);
}

impl LazyStateLocal for State {
    fn lazy_commit_gate(&self, index: usize, buffer: &Buffer, size: (i32, i32)) -> u32 {
        let surface = &self.surfaces[index];
        let Some(gpu) = &self.render.gpu else {
            return gate::NO_GPU;
        };

        let checks = [
            (size != (surface.image.w, surface.image.h), gate::SIZE),
            (buffer.alpha != surface.image.alpha, gate::ALPHA),
            (buffer.ten_bit, gate::BUFFER_TEN_BIT),
        ];

        checks
            .iter()
            .fold(self.texture_gate(surface, gpu), |mask, (blocked, bit)| {
                mask | if *blocked { *bit } else { 0 }
            })
    }

    fn texture_gate(&self, surface: &Surface, gpu: &crate::gpu::Renderer) -> u32 {
        self.texture_gate_with_upload(surface, gpu.takes_commits(surface))
    }

    fn release_uploaded_pixels_with(&mut self, uploaded: impl Fn(&Surface) -> bool) {
        for index in 0..self.surfaces.len() {
            let surface = &self.surfaces[index];
            let bytes = surface.image.w.max(0) as usize * surface.image.h.max(0) as usize * 4;
            let held =
                surface.native_pixels_held() || (bytes > 0 && surface.image.pixels.len() == bytes);

            if (!surface.image.upload.lazy || surface.native_pixels_held())
                && held
                && self.texture_gate_with_upload(surface, uploaded(surface)) == 0
            {
                let surface = &mut self.surfaces[index];
                surface.enter_lazy();
                surface.drop_native_pixels();
            }
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests;

#[cfg(feature = "unit-tests")]
mod hidden_release_tests;
