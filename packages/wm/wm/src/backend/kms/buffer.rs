use super::{Pixels, Plan, plan::Result};
use crate::{
    render::{Damage, direct::DirectPresent},
    state::State,
};

use crate::backend::sprite::{blend_row, blend_xr30_row, expand_xr30, sprite_rect};
use crate::backend::sprite::{blend_sdr_row, sdr_under};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use stilra_sys_display::drm;
use wm_core::layout::Rect;

/// Removes this framebuffer when its scanout allocation leaves the session.
pub(super) struct OwnedFramebuffer {
    card: drm::Card,
    pub id: u32,
}

impl OwnedFramebuffer {
    pub fn new(card: &drm::Card, description: drm::Framebuffer) -> std::io::Result<Self> {
        Ok(Self {
            card: card.clone(),
            id: card.add_fb2(description)?,
        })
    }
}

impl Drop for OwnedFramebuffer {
    fn drop(&mut self) {
        let _ = self.card.remove_fb(self.id);
    }
}

/// Bytes of mapped KMS dumb buffers alive in this process (profiler memory gauge).
pub(crate) static DUMB_BYTES: AtomicUsize = AtomicUsize::new(0);

/// Bytes of the dumb buffers painted at least once. A driver backs a dumb buffer with
/// pages when it is first written or scanned out, so buffers that only stand by for a
/// lost or refused GPU frame count in `DUMB_BYTES` but not here.
pub(crate) static DUMB_PAINTED_BYTES: AtomicUsize = AtomicUsize::new(0);

/// Counts one dumb buffer's size in `DUMB_BYTES` while it lives, and in
/// `DUMB_PAINTED_BYTES` from its first paint.
struct DumbGauge {
    bytes: usize,
    painted: bool,
}

impl DumbGauge {
    fn new(bytes: u64) -> Self {
        let bytes = bytes as usize;
        DUMB_BYTES.fetch_add(bytes, Relaxed);

        Self {
            bytes,
            painted: false,
        }
    }

    fn painted(&mut self) {
        if !std::mem::replace(&mut self.painted, true) {
            DUMB_PAINTED_BYTES.fetch_add(self.bytes, Relaxed);
        }
    }
}

impl Drop for DumbGauge {
    fn drop(&mut self) {
        DUMB_BYTES.fetch_sub(self.bytes, Relaxed);

        if self.painted {
            DUMB_PAINTED_BYTES.fetch_sub(self.bytes, Relaxed);
        }
    }
}

pub(super) struct Buffer {
    pub(super) fb: OwnedFramebuffer,
    pitch: usize,
    format: u32,
    target: Pixels,
    pub(super) damage: Damage,
    gauge: DumbGauge,
}

impl Buffer {
    pub(super) fn new(plan: &Plan, format: u32) -> Result<Self> {
        let (w, h) = (u32::from(plan.mode.hdisplay), u32::from(plan.mode.vdisplay));
        let dumb = plan.card.create_dumb(w, h, 32)?;
        let pitch = dumb.pitch();

        if pitch % 4 != 0 || pitch / 4 < w || dumb.size() < u64::from(pitch) * u64::from(h) {
            return Err("invalid dumb buffer layout".into());
        }

        let fb = OwnedFramebuffer::new(
            &plan.card,
            drm::Framebuffer {
                width: w,
                height: h,
                pixel_format: format,
                handles: [dumb.handle(), 0, 0, 0],
                pitches: [pitch, 0, 0, 0],
                ..Default::default()
            },
        )?;
        let mut damage = Damage::new(w as i32, h as i32);
        damage.add(Rect::new(0, 0, w as i32, h as i32));

        Ok(Self {
            gauge: DumbGauge::new(dumb.size()),
            fb,
            format,
            pitch: pitch as usize,
            target: Pixels::Scanout {
                map: dumb.into_mapping()?,
                width: w as usize,
                stride: pitch as usize / 4,
            },
            damage,
        })
    }

    pub(super) fn matches_output(&self, state: &State) -> bool {
        state.sdr_output.is_none() && (self.format == drm::XR30) == state.output_color.is_some()
    }

    /// Copies this buffer's damage from the Vulkan frame's mirror (`State::gpu_compose_dumb`
    /// composed it, cursor and indicator included); returns the pixels copied.
    pub(super) fn paint_mirror(&mut self, gpu: &crate::gpu::Renderer) -> Result<u64> {
        self.gauge.painted();
        let Pixels::Scanout { map, .. } = &mut self.target else {
            unreachable!()
        };

        let mut target = crate::gpu::DumbTarget {
            bytes: map.bytes_mut(),
            pitch: self.pitch,
            ten_bit: self.format == drm::XR30,
        };

        let copied = gpu.copy_mirror(&mut target, self.damage.iter())?;
        self.damage.clear();

        Ok(copied)
    }

    fn paint_indicator(&mut self, state: &State) {
        for &strip in &state.capture.indicator.strips {
            let pixel = strip.pixel(state.output_color.is_some(), self.format == drm::XR30);

            for (offset, width) in strip.rows(state.bounds(), state.w) {
                self.target[offset..offset + width].fill(pixel);
            }
        }
    }

    /// Copies a presented dma-buf into this buffer. Damage reaches here only when the
    /// scanout request could not put the dma-buf on the primary plane (`Session::scan_out`
    /// clears it otherwise). A GPU dma-buf has no CPU view: the buffer keeps its old
    /// pixels for this frame, and the next frame composes the surface once the Vulkan
    /// import lands (`State::restore_lease`).
    fn copy_dmabuf(&mut self, frame: &DirectPresent) {
        let Pixels::Scanout { map, .. } = &mut self.target else {
            unreachable!()
        };

        let Some(source) = frame.source() else {
            return;
        };

        let bytes = map.bytes_mut();

        for r in self.damage.iter() {
            let start = r.y as usize * self.pitch + r.x as usize * 4;
            let width = r.w as usize * 4;
            let origin = (r.x as usize, r.y as usize);

            if !source.copy_rows(origin, &mut bytes[start..], self.pitch, width, r.h as usize) {
                frame.fault();
                break;
            }
        }
    }

    #[expect(
        clippy::excessive_nesting,
        reason = "quality backlog: flatten nested branches"
    )]
    pub(super) fn paint(&mut self, s: &mut State, cursor: Option<Rect>) -> Result<()> {
        self.gauge.painted();

        if let Some(frame) = s.presented.as_ref().filter(|frame| !frame.is_shm()) {
            self.copy_dmabuf(frame);
        } else if let Some(frame) = &s.presented {
            let b = frame.shm();
            let Pixels::Scanout { map, .. } = &mut self.target else {
                unreachable!()
            };

            for r in self.damage.iter() {
                let x = r.x as usize * 4;
                let y = r.y as usize;
                let width = r.w as usize * 4;
                let rows = map.bytes_mut()[y * self.pitch..]
                    .chunks_exact_mut(self.pitch)
                    .take(r.h as usize)
                    .map(|row| [&mut row[x..x + width], &mut [][..], &mut [][..]]);
                if !b
                    .map
                    .scatter_rows(&*b.file, b.offset + y * b.stride + x, b.stride, width, rows)
                {
                    frame.fault();
                    break;
                }
            }
        } else if let Some(output) = &mut s.output_color {
            std::mem::swap(&mut self.target, &mut output.pixels);
            std::mem::swap(&mut self.damage, &mut s.dirty);
            crate::render::output_color::convert(s);
            std::mem::swap(&mut self.damage, &mut s.dirty);
            std::mem::swap(
                &mut self.target,
                &mut s.output_color.as_mut().unwrap().pixels,
            );
        } else {
            for r in self.damage.iter() {
                for y in r.y..r.y + r.h {
                    let from = 4 * (y * s.w + r.x) as usize;

                    if self.format == drm::XR30 {
                        // An XR30-only plane can still carry SDR after a rejected HDR modeset.
                        let start = from / 4;
                        let row = &mut self.target[start..start + r.w as usize];
                        let expand = |v: u8| (u32::from(v) << 2) | (u32::from(v) >> 6);

                        for (pixel, &[b, g, r, _]) in row
                            .iter_mut()
                            .zip(s.shown_frame()[from..].as_chunks::<4>().0)
                        {
                            *pixel = expand(r) << 20 | expand(g) << 10 | expand(b);
                        }

                        continue;
                    }

                    self.target.write(
                        y as usize * self.pitch + 4 * r.x as usize,
                        &s.shown_frame()[from..from + 4 * r.w as usize],
                    )?
                }
            }
        }

        if s.veil_active() {
            self.shade(s);
        }

        self.paint_indicator(s);
        self.damage.clear();
        let cursor = cursor.filter(|pointer| {
            !s.veil_active()
                || s.veil_areas(Rect::new(pointer.x, pointer.y, 1, 1))
                    .all(|(_, alpha)| alpha != 255)
        });
        let Some(pointer) = cursor else { return Ok(()) };

        let image = s.cursor.image();
        let sprite = sprite_rect(pointer, image);
        let shown = sprite.clip(s.bounds());
        let ten_bit = s.output_color.is_some() || self.format == drm::XR30;
        // HDR codes blend on the SDR frame under the sprite when it holds the picture there.
        let sdr_under = s.presented.is_none() && sdr_under(s, shown);
        let veil = s.veil_areas(shown).next().map_or(0, |(_, alpha)| alpha);

        for y in shown.y..shown.y + shown.h {
            // Logical scanline index; the target maps it through its pitch.
            let start = (y * s.w + shown.x) as usize;
            let pixels = &mut self.target[start..start + shown.w as usize];
            let row = (y - sprite.y) as usize;
            let column = (shown.x - sprite.x) as usize;

            if !ten_bit {
                blend_row(image, row, column, pixels);
                continue;
            }

            // 10-bit outputs take the sprite through the transform frame pixels take:
            // PQ codes on HDR, a plain 8 to 10 bit expansion otherwise.
            let first = row * image.width as usize + column;
            let colors = &image.pixels[first..first + shown.w as usize];

            match &s.output_color {
                Some(output) if sdr_under => {
                    let under = &s.shown_frame()[start * 4..(start + shown.w as usize) * 4];
                    let encode = |from: &[u32], to: &mut [u32]| output.encode(from, to);
                    blend_sdr_row(colors, under, veil, pixels, &encode);
                }
                Some(output) => {
                    blend_xr30_row(colors, pixels, &|from, to| output.encode(from, to));
                }
                None => blend_xr30_row(colors, pixels, &expand_xr30),
            }
        }

        self.damage.add(shown);

        Ok(())
    }

    fn shade(&mut self, state: &State) {
        use crate::session::idle::{shade_pq, shade_rgb, shade_xr30};

        for damage in self.damage.iter() {
            for (area, alpha) in state.veil_areas(damage) {
                for y in area.y..area.y + area.h {
                    let start = (y * state.w + area.x) as usize;
                    let end = start + area.w as usize;

                    // PQ codes converted from the composed frame (`paint`).
                    let pq = state
                        .output_color
                        .as_ref()
                        .filter(|_| state.presented.is_none());

                    if let Some(output) = pq {
                        let frame = &state.shown_frame()[start * 4..end * 4];
                        shade_pq(&mut self.target[start..end], frame, alpha, output);
                    } else if self.format == drm::XR30 {
                        shade_xr30(&mut self.target[start..end], alpha);
                    } else if let Pixels::Scanout { map, .. } = &mut self.target {
                        let start = y as usize * self.pitch + area.x as usize * 4;
                        shade_rgb(
                            &mut map.bytes_mut()[start..start + area.w as usize * 4],
                            alpha,
                        );
                    }
                }
            }
        }
    }
}
