//! Surfaces whose Vulkan texture is the only copy of their pixels.
//!
//! A commit into an existing texture copies the client's damage straight into upload
//! staging and the surface keeps no `Surface::pixels`. Readers that need the pixels
//! call `materialize_pixels`, which reads the texture back.
use super::shm_copy::Prepared;
use super::{Damage, PixelStorage, Rect, State, Surface};
use crate::handlers::Buffer;
use crate::render::direct::DirectPresent;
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
    // 1 << 19 was DIFF: a surface whose row diff paid kept its pixels to diff against.
    // Textured-only commits diff against a table of row hashes (`shm_copy::diff`).
    pub const CORNERS: u32 = 1 << 20;
}

/// Take the prepared vector when possible. Only an exact match within the
/// staging limit lets the commit use the worker's rows or hashes.
fn take_damage(
    current: &Damage,
    bounds: Rect,
    waiting: usize,
    prepared: Option<&mut Prepared>,
) -> (Vec<Rect>, bool) {
    let clipped = || super::shm_copy::clipped_rects(current.iter(), bounds);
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
        if !crate::state::shm_copy::copy_mapping(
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

impl State {
    /// Whether this commit of `buffer` can bypass `Surface::pixels`.
    pub(super) fn lazy_commit_ok(&mut self, index: usize, buffer: &Buffer, bounds: Rect) -> bool {
        let mask = self.lazy_commit_gate(index, buffer, (bounds.w, bounds.h));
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
        let mask = self.lazy_commit_gate(index, buffer, (buffer.w, buffer.h));

        let size = if (buffer.w, buffer.h) == image {
            gate::SIZE
        } else {
            0
        };

        mask & !size == 0
    }

    /// `gate` bits that block this commit of `buffer`; 0 when it can bypass pixels.
    fn lazy_commit_gate(&self, index: usize, buffer: &Buffer, size: (i32, i32)) -> u32 {
        let surface = &self.surfaces[index];
        let Some(gpu) = &self.render.gpu else {
            return gate::NO_GPU;
        };

        let checks = [
            (size != (surface.image_w, surface.image_h), gate::SIZE),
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
            // A hidden surface that is already textured-only stays so: the frame uploads
            // its commits (`gpu::compose`) and readers read the texture back. One with
            // pixels keeps them until it shows, because hidden workspaces defer the
            // upload of pixel damage.
            (!surface.mapped || (!shown && !surface.lazy), gate::HIDDEN),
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
            // Rounded-corner detection reads alpha pixels of windows and popups; it follows
            // the client buffer's corner blocks (`corner_key`) unless a transform hides them.
            (
                surface.alpha && surface.has_pixel_corners() && !surface.corner_key_supported(),
                gate::CORNERS,
            ),
            (self.capture.blocks_lazy(), gate::CAPTURE_BLOCKS),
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
                surface.forget_row_hashes();
            }
        }
    }

    /// Copies `buffer`'s damage into staging for the next frame's texture upload.
    /// Returns false when the shm buffer is unreadable.
    pub(super) fn commit_lazily(&mut self, index: usize, buffer: &Buffer, bounds: Rect) -> bool {
        let Some(gpu) = &mut self.render.gpu else {
            return false;
        };

        let surface = &mut self.surfaces[index];

        if !surface.lazy {
            surface.pixels = PixelStorage::default();
            surface.lazy = true;
            surface.forget_row_hashes();
        }

        // A surface whose diff failed tries again later: its content can change character.
        if surface.diff_score <= DIFF_OFF {
            surface.diff_score += 1;
        }

        // Rows go to the texture as copied; no row is known solid.
        surface.solid_rows.iter_mut().for_each(|row| *row = None);

        // A deferred commit may bring its rows, copied off the event loop.
        let prepared = self.applying_copy.take_if(|(id, _)| *id == surface.id);
        let mut prepared = prepared.map(|(_, ticket)| self.shm_copies.take(&ticket));

        if matches!(prepared, Some(Prepared::Superseded)) {
            // The newer commit applying next in this dispatch copies this damage.
            return true;
        }

        // Changed row bands that replace the damage (`shm_copy::diff`), once diffed.
        let mut diffed = None;

        // Past the limit, one copy of the bounding area from this buffer replaces
        // every waiting commit: the buffer holds the newest pixels everywhere, and
        // sliding damage cannot grow the list without bound (SYS-03).
        let (waiting, extent) = gpu.commit_extent(surface.id);
        let (mut damages, matches) =
            take_damage(&surface.damage, bounds, waiting, prepared.as_mut());

        let unused = match prepared {
            Some(Prepared::Hashed { regions, diff, .. }) if matches => {
                diffed = surface.take_row_diff(Some(diff)).map(Some);
                regions
            }
            Some(Prepared::Copied {
                mut regions, diff, ..
            }) if matches => {
                surface.take_row_diff(diff);
                diffed = Some(None);

                // A hash-only job brought no rows: the damage copies below.
                if !regions.is_empty() && regions.iter_mut().all(|(_, rows)| gpu.commit_owns(rows))
                {
                    let mut copy = surface.commit_copy_span(bounds, 2);
                    super::shm::set_copied(
                        &mut copy,
                        damages.iter().map(super::shm::area_px).sum(),
                    );

                    for (rect, rows) in regions {
                        let _ = gpu.commit_attach(surface.id, rect, rows);
                    }

                    surface.row_epoch = surface.row_epoch.wrapping_add(1);

                    return true;
                }

                regions
            }
            // Damage or the waiting commits changed since the copy started.
            Some(
                Prepared::Copied { regions, .. }
                | Prepared::Hashed { regions, .. }
                | Prepared::Inline(regions),
            ) => regions,
            Some(Prepared::Pixels { .. } | Prepared::Superseded) | None => Vec::new(),
        };

        for (_, rows) in unused {
            gpu.commit_return(surface.id, rows);
        }

        let mapping = std::cell::OnceCell::new();
        let bands = match diffed {
            Some(bands) => bands,
            None if surface.diffs_rows(&damages, bounds) => {
                let Ok(map) = mapping.get_or_init(|| buffer.read_mapping()) else {
                    return false;
                };
                match surface.diff_rows_inline(buffer, map, &damages, bounds) {
                    Ok(bands) => bands,
                    Err(()) => return false,
                }
            }
            None => {
                surface.forget_rows(&damages);
                None
            }
        };

        surface.row_epoch = surface.row_epoch.wrapping_add(1);

        // The rows that changed are this commit's damage, for the copy and the scene.
        if let Some(bands) = bands {
            surface.damage.clear();
            bands.iter().for_each(|band| surface.damage.add(*band));
            damages = bands;
        }

        let mut copy = surface.commit_copy_span(bounds, 0);

        if waiting + damages.len() > COMMIT_LIMIT
            && let Some(merged) = damages.iter().copied().chain(extent).reduce(Rect::union)
        {
            gpu.discard_commits(surface.id);
            damages = vec![merged.clip(bounds)];
        }

        super::shm::set_copied(&mut copy, damages.iter().map(super::shm::area_px).sum());

        copy_inline_damage(gpu, surface.id, buffer, damages, || {
            mapping
                .get_or_init(|| buffer.read_mapping())
                .as_ref()
                .ok()
                .map(|map| &***map)
        })
    }

    /// Commit only the imported extent. Source rows still use the client's stride.
    pub(super) fn import_shm_lazily(
        &mut self,
        index: usize,
        attachment: &DirectPresent,
        bounds: Rect,
    ) -> bool {
        let buffer = attachment.shm();
        self.surfaces[index].set_shm_image(bounds, buffer);

        // The GPU copies the damage from the client's pages when it can.
        if self.commit_from_client_pages(index, attachment, bounds)
            || self.commit_lazily(index, buffer, bounds)
        {
            return true;
        }

        self.surfaces[index]
            .obj
            .post_error(0u32, "unreadable shm buffer");

        false
    }

    /// The renderer lost its textures. A lazy surface reads its image again from the
    /// client buffer of its last commit when that still exists (`shm_restore`). Otherwise
    /// the compositor has no copy: the client is sent its current configure again (same
    /// size, new serial); the Stilra clients repaint on any configure, other clients only
    /// if their toolkit does, else when they next commit.
    pub(crate) fn forget_lazy_pixels(&mut self) {
        let mut asked = false;

        for index in 0..self.surfaces.len() {
            let surface = &mut self.surfaces[index];

            if surface.lazy {
                let bytes = surface.image_w.max(0) as usize * surface.image_h.max(0) as usize * 4;
                surface.lazy = false;
                surface.pixels_lost = true;
                surface.forget_native_texture();

                if !self.reimport_lost_pixels(index) {
                    let surface = &mut self.surfaces[index];
                    surface.pixels = PixelStorage::new(bytes);
                    asked |= surface.request_repaint(&mut self.serial);
                }

                self.surfaces[index].forget_row_hashes();
            }
        }

        if asked {
            self.flush_configures();
        }
    }
}

#[cfg(test)]
mod tests;
