use super::{Damage, Surface};
use wm_core::layout::Rect;

/// Only exposed pixels need repainting. Keep the entire surface's
/// cached pixels so exposing a covered region needs no client round trip.
pub(crate) fn project(dirty: &mut Damage, surfaces: &[Surface], index: usize, has_floats: bool) {
    let source = &surfaces[index];

    if source.rect.is_none() {
        return;
    }

    let buffer = source.buffer_rect();
    let content = source.content();

    for local in source.damage.iter() {
        let rect = Rect::new(
            buffer.x.saturating_add(local.x),
            buffer.y.saturating_add(local.y),
            local.w,
            local.h,
        )
        .clip(content);

        if source.stack == -2 || has_floats && source.stack_root.is_none() && source.stack <= 0 {
            visible(dirty, rect, surfaces, 0, source.stack == -2);
        } else {
            dirty.add(rect);
        }
    }
}

fn visible(dirty: &mut Damage, rect: Rect, surfaces: &[Surface], depth: usize, background: bool) {
    // Bound stack use for adversarial layer arrangements. Excess fragments
    // fall back to ordinary composition.
    if depth < 16 {
        for (i, s) in surfaces.iter().enumerate() {
            let above = if background {
                s.stack > -2
            } else {
                s.stack_root.is_some()
            };

            if !above || !s.mapped || s.rect.is_none() {
                continue;
            }

            let image = s.buffer_rect().clip(s.content());

            if !opaque_image(s, image) {
                continue;
            }

            let opaque = if image == s.content() {
                s.rect.unwrap()
            } else {
                image
            };
            let cover = rect.clip(opaque);

            if cover.w == 0 || cover.h == 0 {
                continue;
            }

            let right = cover.x + cover.w;
            let bottom = cover.y + cover.h;

            for gap in [
                Rect::new(rect.x, rect.y, rect.w, cover.y - rect.y),
                Rect::new(rect.x, bottom, rect.w, rect.y + rect.h - bottom),
                Rect::new(rect.x, cover.y, cover.x - rect.x, cover.h),
                Rect::new(right, cover.y, rect.x + rect.w - right, cover.h),
            ] {
                if gap.w > 0 && gap.h > 0 {
                    visible(dirty, gap, &surfaces[i + 1..], depth + 1, background);
                }
            }
            return;
        }
    }

    dirty.add(rect);
}

/// Split damage at opaque float boundaries. Each piece can start composition
/// at the highest surface covering it, even when the original damage crosses it.
pub(super) fn pieces<'a>(
    r: Rect,
    floats: &'a [Surface],
    previous: &'a [Rect],
) -> impl Iterator<Item = Rect> + 'a {
    let (mut x, mut y) = (r.x, r.y);
    let right = x + r.w;
    let bottom = y + r.h;
    let mut band_end = bottom;
    std::iter::from_fn(move || {
        loop {
            if y >= bottom || r.w == 0 {
                return None;
            }

            let mut end = right;
            let mut boundary = |rect: Rect| {
                let b = rect.clip(r);

                if b.w == 0 || b.h == 0 {
                    return false;
                }

                if b.y > y {
                    band_end = band_end.min(b.y);
                } else if b.y + b.h > y {
                    band_end = band_end.min(b.y + b.h);

                    if b.x > x {
                        end = end.min(b.x);
                    } else if b.x + b.w > x {
                        end = end.min(b.x + b.w);
                        return true;
                    }
                }

                false
            };

            let mut repeated = false;

            for &rect in previous {
                repeated |= boundary(rect);
            }

            for s in floats.iter().filter(|s| s.stack_root.is_some()) {
                let Some(tile) = s.rect else { continue };
                let image = super::image_rect(s);
                let content = s.content();
                let solid = opaque_image(s, image);

                if s.border {
                    boundary(tile);

                    if solid && image == content {
                        continue;
                    }

                    boundary(content);
                }

                if solid {
                    boundary(image);
                }
            }

            let piece = Rect::new(x, y, end - x, band_end - y);
            x = end;

            if x == right {
                x = r.x;
                y = band_end;
                band_end = bottom;
            }

            if !repeated {
                return Some(piece);
            }
        }
    })
}

pub(super) fn opaque_image(s: &Surface, image: Rect) -> bool {
    if !s.alpha {
        return true;
    }

    let b = s.buffer_rect();

    s.opaque
        .covers(Rect::new(image.x - b.x, image.y - b.y, image.w, image.h))
}

/// The visible rectangle lives in the output frame. Clipped margins remain in the shadow.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct FrameImage {
    id: u32,
    pub(crate) buffer: Rect,
    pub(crate) visible: Rect,
}

impl super::State {
    fn top_frame_image(&self) -> Option<FrameImage> {
        if self.gpu.is_some() || self.effects_enabled || self.hdr_active || self.banner.is_some() {
            return None;
        }

        let scene = crate::effects::Scene {
            surfaces: &self.surfaces,
            model: &self.model,
            bounds: self.bounds(),
            pixel_pool: self.pixel_pool.as_ref(),
        };

        let top = scene.ordered().filter(|s| s.rect.is_some()).last()?;
        let visible = super::image_rect(top).clip(scene.bounds);

        (top.mapped
            && !top.alpha
            && !top.ten_bit
            && top.color.is_none()
            && top.hdr.is_none()
            && visible.w > 0
            && visible.h > 0)
            .then(|| FrameImage {
                id: top.id,
                buffer: top.buffer_rect(),
                visible,
            })
    }

    pub(crate) fn restore_frame_image(&mut self) {
        let Some(image) = self.frame_image.take() else {
            return;
        };

        let Some(s) = self
            .surfaces
            .iter_mut()
            .find(|s| s.id == image.id && s.mapped && !s.pixels.is_empty())
        else {
            return;
        };
        let r = image.visible;
        let src = (r.y as usize * self.w as usize + r.x as usize) * 4;
        let dst = ((r.y - image.buffer.y) as usize * image.buffer.w as usize
            + (r.x - image.buffer.x) as usize)
            * 4;
        wm_sys::memory::copy_opaque(
            &mut s.pixels[dst..],
            image.buffer.w as usize * 4,
            &self.frame[src..],
            self.w as usize * 4,
            r.w as usize * 4,
            r.h as usize,
        );
    }

    #[expect(
        clippy::items_after_statements,
        reason = "quality backlog: move local items"
    )]
    pub(crate) fn commit_frame_image(&mut self, index: usize) -> Option<FrameImage> {
        let s = &self.surfaces[index];

        if s.pending.is_none() {
            if self.frame_image.is_some_and(|image| image.id == s.id) && s.color.is_some() {
                self.restore_frame_image();
            }

            return None;
        }

        // Changing another surface cannot overwrite this one until compose.
        if self.frame_image.is_some_and(|image| image.id != s.id) {
            return None;
        }

        use wayland_server::Resource;
        let buffer = s
            .pending
            .as_ref()
            .and_then(Option::as_ref)
            .and_then(|b| b.data::<crate::handlers::Buffer>());
        let same_format = buffer.is_some_and(|b| {
            !b.alpha && !b.ten_bit && b.w.min(self.w) == s.image_w && b.h.min(self.h) == s.image_h
        });
        // A clean output already holds every undamaged visible pixel.
        let direct = self.top_frame_image().filter(|image| {
            image.id == s.id
                && same_format
                && (self.frame_image == Some(*image) || self.dirty.is_empty())
        });

        if self.frame_image != direct {
            let alignment = direct.zip(buffer).and_then(|(image, b)| {
                let r = image.visible;
                let output_stride = self.w as usize * 4;
                let src = b.offset
                    + (r.y - image.buffer.y) as usize * b.stride
                    + (r.x - image.buffer.x) as usize * 4;
                let dst = r.y as usize * output_stride + r.x as usize * 4;
                (r.w as usize * r.h as usize * 4 >= 1024 * 1024 && b.stride == output_stride)
                    .then_some((dst, src))
            });
            self.restore_frame_image();

            if let Some((dst, src)) = alignment {
                self.frame.align_view(dst, src);
            }

            self.frame_image = direct;
        }

        direct
    }

    pub(super) fn compose_frame_image(&mut self) -> bool {
        let Some(image) = self.frame_image else {
            return false;
        };

        if self.top_frame_image() != Some(image)
            || !self.dirty.iter().all(|r| r.clip(image.visible) == r)
        {
            self.restore_frame_image();
            return false;
        }

        let changed = !self.dirty.is_empty();
        super::output_color::convert(self);
        self.capture.record(&self.dirty);
        self.dirty.clear();

        changed
    }
}
