use super::{PixelStorage, Rect, State, Surface};
use crate::lazy::LazyStateOps as _;
use crate::lazy_leave::LazyLeaveStateOps as _;
use crate::scaled::ScaledStateOps as _;
use crate::shm_gpu::ShmGpuStateOps as _;
use crate::shm_restore::ShmRestoreSurfaceOps as _;
use wayland_server::Resource;
use wm_buffer::shm::{Buffer, DIFF_MIN_ROWS, Image};
use wm_commit_intake::lazy_renderer::GpuLazyRenderer;
use wm_commit_model::direct::DirectPresent;
use wm_commit_shm::holds::{GpuShmHoldsRenderer, MIN_PINNED_BYTES};

/// Pools at least this large drop their compositor PTEs immediately after an
/// infrequent CPU read or hash completes so large unsealed/fallback SHM surfaces
/// do not inflate WM RSS/PSS between `shm_warm` sweeps.
pub const LARGE_DISCARD_BYTES: usize = 8 << 20;
/// Minimum interval between large mapped SHM CPU reads for immediate PTE discard;
/// faster commits (e.g. 30–120 Hz animations) stay warm and evict via `shm_warm`.
pub const LARGE_DISCARD_COOLDOWN_NS: u64 = 250_000_000;

/// `State` operations of this module.
pub trait ShmStateOps {
    fn import_shm(&mut self, index: usize, attachment: &DirectPresent, retain: bool) -> bool;

    /// Drops compositor PTEs for a large SHM mapping whose CPU read or hash just
    /// finished when commits are infrequent (<= 4 Hz), unless a background copy
    /// or GPU udmabuf hold still uses it.
    fn discard_large_shm(&mut self, index: usize, buffer: &Buffer);

    fn discard_large_shm_at(&mut self, index: usize, buffer: &Buffer, now: u64);

    fn import_shm_image(&mut self, index: usize, attachment: &DirectPresent, retain: bool) -> bool;

    /// Bytes of the row-diff scratch (profiler memory gauge).
    fn row_scratch_bytes(&self) -> usize;
}

impl ShmStateOps for State {
    fn import_shm(&mut self, index: usize, attachment: &DirectPresent, retain: bool) -> bool {
        let discard = !retain && !self.surfaces[index].mapped;

        if !self.import_shm_image(index, attachment, retain) {
            return false;
        }

        self.surfaces[index].note_shm_source(attachment.buffer());

        if discard {
            // The surface's pixel storage holds the initial image for rendering.
            attachment.shm().map.discard_resident_pages();
        }

        true
    }

    #[inline]
    fn discard_large_shm(&mut self, index: usize, buffer: &Buffer) {
        self.discard_large_shm_at(index, buffer, stilra_sys::time::monotonic_ns());
    }

    fn discard_large_shm_at(&mut self, index: usize, buffer: &Buffer, now: u64) {
        let id = self.surfaces[index].id;

        if buffer.map.mapped_bytes() < LARGE_DISCARD_BYTES
            || !buffer.map.recently_read()
            || self.shm.copies.reading_map(&buffer.map)
            || self
                .render
                .gpu
                .as_ref()
                .is_some_and(|gpu| gpu.holds_shm(id))
        {
            return;
        }

        let prev = self.surfaces[index]
            .image
            .upload
            .last_large_shm_ns
            .replace(now);

        if prev.is_none_or(|p| now.saturating_sub(p) >= LARGE_DISCARD_COOLDOWN_NS) {
            buffer.map.discard_resident_pages();
        }
    }

    fn import_shm_image(&mut self, index: usize, attachment: &DirectPresent, retain: bool) -> bool {
        let output = self.bounds();
        let buffer = attachment.shm();

        // Match the texture against the same clipped extent as the CPU image.
        let (width, height) = self.import_size(index, (buffer.w, buffer.h));
        let bounds = Rect::new(0, 0, width, height);

        if !retain && self.lazy_commit_ok(index, buffer, bounds) {
            return self.import_shm_lazily(index, attachment, bounds);
        }

        self.leave_lazy(index, buffer, bounds);
        let surface = &mut self.surfaces[index];
        let new_image = !surface.mapped
            || width != surface.image.w
            || height != surface.image.h
            || buffer.alpha != surface.image.alpha
            || buffer.ten_bit != surface.image.ten_bit
            || surface.image.upload.lost;

        if new_image {
            if let Some(rect) = surface.rect {
                self.dirty.add(rect);
            }

            surface.damage.clear();
            surface.damage.add(bounds);
        }

        if retain {
            let last = buffer.offset + buffer.image_span(bounds) - 1;

            if !buffer
                .read_mapping()
                .is_ok_and(|map| map.copy_rows(last, 1, &mut [0], 1, 1, 1))
            {
                surface.obj.post_error(0u32, "unreadable shm buffer");
                return false;
            }

            if surface
                .held
                .as_ref()
                .is_none_or(|old| old.buffer() != attachment.buffer())
                && surface.damage.is_empty()
            {
                self.dirty.add(output);
            }

            surface.held = Some(attachment.clone());
            surface.image.hdr = None;
            surface.image.w = width;
            surface.image.h = height;
            surface.image.alpha = buffer.alpha;
            surface.image.ten_bit = buffer.ten_bit;
            return true;
        }

        let image_bytes = width as usize * height as usize * 4;
        let skip_solid = surface.scaling.resample
            || (self.render.gpu.is_some() && image_bytes >= MIN_PINNED_BYTES);
        surface.image.upload.lost = false;

        if new_image && skip_solid && self.apply_prepared_pixels(index, buffer, bounds) {
            if self.surfaces[index].mapped {
                self.discard_large_shm(index, buffer);
            }

            return true;
        }

        let surface = &mut self.surfaces[index];

        if surface.image.pixels.len() != image_bytes {
            surface.image.pixels.resize_for_full_overwrite(image_bytes);
        }

        if (!skip_solid && buffer.alpha) || !new_image {
            let scratch_bytes = width as usize * height.min(16) as usize * 4;

            if self.shm.row_scratch.len() < scratch_bytes {
                self.shm.row_scratch = PixelStorage::new(scratch_bytes);
            }

            self.shm.row_scratch_used = true;
        }

        surface.set_shm_image(bounds, buffer);

        if new_image && skip_solid {
            surface.image.solid_rows.clear();
        }

        let copied = self.copy_shm_damage(index, buffer, new_image);

        if copied && self.surfaces[index].mapped {
            self.discard_large_shm(index, buffer);
        }

        copied
    }
    #[inline]
    fn row_scratch_bytes(&self) -> usize {
        self.shm.row_scratch.resident_bytes()
    }
}

trait ShmStateLocal {
    fn apply_prepared_pixels(&mut self, index: usize, buffer: &Buffer, bounds: Rect) -> bool;

    /// Copies the surface's damage from `buffer` into its pixels (or the output frame).
    fn copy_shm_damage(&mut self, index: usize, buffer: &Buffer, new_image: bool) -> bool;
}

impl ShmStateLocal for State {
    fn apply_prepared_pixels(&mut self, index: usize, buffer: &Buffer, bounds: Rect) -> bool {
        let id = self.surfaces[index].id;
        let Some((_, ticket)) = self.shm.applying.take_if(|(copy_id, _)| *copy_id == id) else {
            return false;
        };

        match self.shm.copies.take(&ticket) {
            wm_buffer::shm::copies::Prepared::Pixels {
                width,
                height,
                pixels,
            } if width == bounds.w && height == bounds.h => {
                let surface = &mut self.surfaces[index];
                let mut copy = surface.commit_copy_span(bounds, 2);
                set_copied(&mut copy, area_px(&bounds));
                surface.image.pixels = pixels;
                surface.set_shm_image(bounds, buffer);
                surface.image.solid_rows.clear();
                true
            }
            wm_buffer::shm::copies::Prepared::Copied { regions, .. }
            | wm_buffer::shm::copies::Prepared::Hashed { regions, .. }
            | wm_buffer::shm::copies::Prepared::Inline(regions) => {
                if let Some(gpu) = &mut self.render.gpu {
                    for (_, rows) in regions {
                        gpu.commit_return(id, rows);
                    }
                }

                false
            }
            wm_buffer::shm::copies::Prepared::Pixels { .. }
            | wm_buffer::shm::copies::Prepared::Superseded => false,
        }
    }
    fn copy_shm_damage(&mut self, index: usize, buffer: &Buffer, new_image: bool) -> bool {
        let surface = &mut self.surfaces[index];
        let bounds = Rect::new(0, 0, surface.image.w, surface.image.h);
        let mut copy = surface.commit_copy_span(bounds, 0);
        let mut copied_px = 0;

        // A surface whose diff failed tries again later: its content can change character.
        surface.image.upload.rows.retry();

        // Damage rects that diffed to fewer changed rows replace the client's claim.
        let mut narrowed = std::mem::take(&mut self.shm.row_bands);
        narrowed.clear();
        let mut diffed = false;
        let mut diffed_area = 0_i64;
        let source = std::cell::OnceCell::new();

        for damage in surface.damage.iter() {
            let damage = damage.clip(bounds);

            if damage.w == 0 || damage.h == 0 {
                continue;
            }

            let Ok(map) = source.get_or_init(|| buffer.read_mapping()) else {
                surface.obj.post_error(0u32, "unreadable shm buffer");
                return false;
            };

            let (y, rows) = (damage.y as usize, damage.h as usize);
            let diff = !new_image
                && surface.image.upload.rows.enabled()
                && damage.h >= DIFF_MIN_ROWS
                && surface.image.pixels.len() == bounds.w as usize * bounds.h as usize * 4
                && self.shm.row_scratch.len() >= damage.w as usize * 4
                && (!buffer.alpha
                    || surface.image.solid_rows.is_empty()
                    || surface.image.solid_rows[y..y + rows]
                        .iter()
                        .all(Option::is_none));

            if diff {
                diffed = true;
                diffed_area += i64::from(damage.w) * i64::from(damage.h);
                let first = narrowed.len();
                let image = Image {
                    width: bounds.w as usize,
                    pixels: &mut surface.image.pixels,
                    solid_rows: &mut surface.image.solid_rows,
                };
                let scratch = &mut self.shm.row_scratch;
                if !buffer.copy_changed(map, damage, image, scratch, &mut narrowed) {
                    surface.obj.post_error(0u32, "unreadable shm buffer");
                    return false;
                }

                copied_px += narrowed[first..].iter().map(area_px).sum::<u64>();
                continue;
            }

            copied_px += area_px(&damage);
            narrowed.push(damage);

            let readable = buffer.copy_damage(
                map,
                damage,
                new_image,
                Image {
                    width: bounds.w as usize,
                    pixels: &mut surface.image.pixels,
                    solid_rows: &mut surface.image.solid_rows,
                },
                &mut self.shm.row_scratch,
            );

            if !readable {
                surface.obj.post_error(0u32, "unreadable shm buffer");
                return false;
            }
        }

        set_copied(&mut copy, copied_px);

        if diffed {
            let area = |r: &Rect| i64::from(r.w) * i64::from(r.h);
            let kept: i64 = narrowed.iter().map(area).sum();
            surface.damage.clear();

            for &rect in &narrowed {
                surface.damage.add(rect);
            }

            surface
                .image
                .upload
                .rows
                .compared_pixels(kept * 2 <= diffed_area);
        }

        self.shm.row_bands = narrowed;
        true
    }
}

/// `Surface` operations of this module.
pub trait ShmSurfaceOps {
    /// `commit-copy` span of one commit's damage copy: declared damage pixels inside `bounds`
    /// (arg2); the caller records the bytes it really wrote with `set_copied` (arg1).
    fn commit_copy_span(&self, bounds: Rect, path: u64) -> Option<stilra_trace::profile::Span>;

    fn set_shm_image(&mut self, bounds: Rect, buffer: &Buffer);
}

impl ShmSurfaceOps for Surface {
    fn commit_copy_span(&self, bounds: Rect, path: u64) -> Option<stilra_trace::profile::Span> {
        stilra_trace::profile::span!("commit-copy", {
            let pixels: u64 = self
                .damage
                .iter()
                .map(|damage| area_px(&damage.clip(bounds)))
                .sum();

            [self.id.into(), 0, pixels, path]
        })
    }

    fn set_shm_image(&mut self, bounds: Rect, buffer: &Buffer) {
        self.image
            .solid_rows
            .resize(if buffer.alpha { bounds.h as usize } else { 0 }, None);
        self.image.w = bounds.w;
        self.image.h = bounds.h;
        self.image.alpha = buffer.alpha;
        self.image.ten_bit = buffer.ten_bit;
    }
}

/// Pixels of a clipped rect.
pub fn area_px(rect: &Rect) -> u64 {
    rect.w.max(0) as u64 * rect.h.max(0) as u64
}

/// Records on a `commit-copy` span the bytes written after row-diff and merging (arg1).
pub fn set_copied(span: &mut Option<stilra_trace::profile::Span>, pixels: u64) {
    if let Some(span) = span {
        span.set_arg(1, pixels * 4);
    }
}

pub use wm_commit_shm::holds;

#[cfg(test)]
mod tests;
