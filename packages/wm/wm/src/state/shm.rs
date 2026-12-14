use super::lazy::{DIFF_OFF, DIFF_RETRY};
use super::{PixelStorage, Rect, State, Surface};
use crate::handlers::Buffer;
use crate::render::direct::DirectPresent;
use wayland_server::Resource;

impl State {
    pub(super) fn import_shm(
        &mut self,
        index: usize,
        attachment: &DirectPresent,
        retain: bool,
    ) -> bool {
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

    fn import_shm_image(&mut self, index: usize, attachment: &DirectPresent, retain: bool) -> bool {
        let output = self.bounds();
        let buffer = attachment.shm();

        // A fractional-scale buffer can extend past the output by a pixel.
        // Match the texture against the same clipped extent as the CPU image.
        let (max_w, max_h) = self.import_limit(index);
        let width = buffer.w.min(max_w);
        let height = buffer.h.min(max_h);
        let bounds = Rect::new(0, 0, width, height);

        if !retain && self.lazy_commit_ok(index, buffer, bounds) {
            return self.import_shm_lazily(index, attachment, bounds);
        }

        self.leave_lazy(index, buffer, bounds);
        let surface = &mut self.surfaces[index];
        let new_image = !surface.mapped
            || width != surface.image_w
            || height != surface.image_h
            || buffer.alpha != surface.alpha
            || buffer.ten_bit != surface.ten_bit
            || surface.pixels_lost;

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
            surface.hdr = None;
            surface.image_w = width;
            surface.image_h = height;
            surface.alpha = buffer.alpha;
            surface.ten_bit = buffer.ten_bit;
            return true;
        }

        let image_bytes = width as usize * height as usize * 4;
        let skip_solid = surface.scaling.resample
            || (self.render.gpu.is_some()
                && image_bytes >= crate::render::gpu::pinned::MIN_PINNED_BYTES);
        surface.pixels_lost = false;

        if new_image && skip_solid && self.apply_prepared_pixels(index, buffer, bounds) {
            return true;
        }

        let surface = &mut self.surfaces[index];

        if surface.pixels.len() != image_bytes {
            surface.pixels.resize_for_full_overwrite(image_bytes);
        }

        if (!skip_solid && buffer.alpha) || !new_image {
            let scratch_bytes = width as usize * height.min(16) as usize * 4;

            if self.row_scratch.len() < scratch_bytes {
                self.row_scratch = PixelStorage::new(scratch_bytes);
            }
        }

        surface.set_shm_image(bounds, buffer);

        if new_image && skip_solid {
            surface.solid_rows.clear();
        }

        self.copy_shm_damage(index, buffer, new_image)
    }

    fn apply_prepared_pixels(&mut self, index: usize, buffer: &Buffer, bounds: Rect) -> bool {
        let id = self.surfaces[index].id;
        let Some((_, ticket)) = self.applying_copy.take_if(|(copy_id, _)| *copy_id == id) else {
            return false;
        };

        match self.shm_copies.take(&ticket) {
            super::shm_copy::Prepared::Pixels {
                width,
                height,
                pixels,
            } if width == bounds.w && height == bounds.h => {
                let surface = &mut self.surfaces[index];
                let mut copy = surface.commit_copy_span(bounds, 2);
                set_copied(&mut copy, area_px(&bounds));
                surface.pixels = pixels;
                surface.set_shm_image(bounds, buffer);
                surface.solid_rows.clear();
                true
            }
            super::shm_copy::Prepared::Copied { regions, .. }
            | super::shm_copy::Prepared::Hashed { regions, .. }
            | super::shm_copy::Prepared::Inline(regions) => {
                if let Some(gpu) = &mut self.render.gpu {
                    for (_, rows) in regions {
                        gpu.commit_return(id, rows);
                    }
                }

                false
            }
            super::shm_copy::Prepared::Pixels { .. } | super::shm_copy::Prepared::Superseded => {
                false
            }
        }
    }
}

impl State {
    /// Copies the surface's damage from `buffer` into its pixels (or the output frame).
    fn copy_shm_damage(&mut self, index: usize, buffer: &Buffer, new_image: bool) -> bool {
        let surface = &mut self.surfaces[index];
        let bounds = Rect::new(0, 0, surface.image_w, surface.image_h);
        let mut copy = surface.commit_copy_span(bounds, 0);
        let mut copied_px = 0;

        // A surface whose diff failed tries again later: its content can change character.
        if surface.diff_score <= DIFF_OFF {
            surface.diff_score += 1;
        }

        // Damage rects that diffed to fewer changed rows replace the client's claim.
        let mut narrowed: Option<Vec<Rect>> = None;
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
                && surface.diff_score > DIFF_OFF
                && damage.h >= crate::handlers::DIFF_MIN_ROWS
                && surface.pixels.len() == bounds.w as usize * bounds.h as usize * 4
                && self.row_scratch.len() >= damage.w as usize * 4
                && (!buffer.alpha
                    || surface.solid_rows.is_empty()
                    || surface.solid_rows[y..y + rows].iter().all(Option::is_none));

            if diff {
                diffed = true;
                diffed_area += i64::from(damage.w) * i64::from(damage.h);
                let Some(bands) = buffer.copy_changed(
                    map,
                    damage,
                    (bounds.w as usize, &mut surface.pixels),
                    &mut surface.solid_rows,
                    &mut self.row_scratch,
                ) else {
                    surface.obj.post_error(0u32, "unreadable shm buffer");
                    return false;
                };

                copied_px += bands.iter().map(area_px).sum::<u64>();
                narrowed.get_or_insert_with(Vec::new).extend(bands);
                continue;
            }

            copied_px += area_px(&damage);
            narrowed.get_or_insert_with(Vec::new).push(damage);

            let readable = buffer.copy_damage(
                map,
                damage,
                bounds.w as usize,
                new_image,
                &mut surface.pixels,
                &mut surface.solid_rows,
                &mut self.row_scratch,
            );

            if !readable {
                surface.obj.post_error(0u32, "unreadable shm buffer");
                return false;
            }
        }

        set_copied(&mut copy, copied_px);

        if diffed && let Some(rects) = narrowed {
            let area = |r: &Rect| i64::from(r.w) * i64::from(r.h);
            let kept: i64 = rects.iter().map(area).sum();
            surface.damage.clear();

            for rect in rects {
                surface.damage.add(rect);
            }

            // At least half the diffed pixels unchanged pays for the pass; an unproven
            // surface that fails it backs off for `DIFF_RETRY` commits, a proven one decays.
            let score = surface.diff_score;
            surface.diff_score = if kept * 2 <= diffed_area {
                (score + 1).min(4)
            } else if score > 1 {
                score - 1
            } else {
                DIFF_RETRY
            };
        }

        true
    }
}

impl State {
    /// Bytes of the row-diff scratch (profiler memory gauge).
    pub(crate) fn row_scratch_bytes(&self) -> usize {
        self.row_scratch.resident_bytes()
    }
}

impl Surface {
    /// `commit-copy` span of one commit's damage copy: declared damage pixels inside `bounds`
    /// (arg2); the caller records the bytes it really wrote with `set_copied` (arg1).
    pub(super) fn commit_copy_span(
        &self,
        bounds: Rect,
        path: u64,
    ) -> Option<stilra_trace::profile::Span> {
        stilra_trace::profile::span!("commit-copy", {
            let pixels: u64 = self
                .damage
                .iter()
                .map(|damage| area_px(&damage.clip(bounds)))
                .sum();

            [self.id.into(), 0, pixels, path]
        })
    }

    pub(super) fn set_shm_image(&mut self, bounds: Rect, buffer: &Buffer) {
        self.solid_rows
            .resize(if buffer.alpha { bounds.h as usize } else { 0 }, None);
        self.image_w = bounds.w;
        self.image_h = bounds.h;
        self.alpha = buffer.alpha;
        self.ten_bit = buffer.ten_bit;
    }
}

/// Pixels of a clipped rect.
pub(super) fn area_px(rect: &Rect) -> u64 {
    rect.w.max(0) as u64 * rect.h.max(0) as u64
}

/// Records on a `commit-copy` span the bytes written after row-diff and merging (arg1).
pub(super) fn set_copied(span: &mut Option<stilra_trace::profile::Span>, pixels: u64) {
    if let Some(span) = span {
        span.set_arg(1, pixels * 4);
    }
}
