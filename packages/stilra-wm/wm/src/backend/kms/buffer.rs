use super::{Pixels, Plan, plan::Result};
use crate::{
    render::{Damage, direct::DirectPresent},
    state::State,
};

use crate::backend::sprite::{blend_row, blend_xr30_row, expand_xr30, sprite_rect};

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use stilra_sys_display::drm;
use wm_core::layout::Rect;

/// Removes this framebuffer when its scanout allocation leaves the session.
pub(super) struct OwnedFramebuffer {
    card: drm::Card,
    pub id: u32,
}

impl OwnedFramebuffer {
    pub(super) fn close(mut self) -> std::io::Result<u32> {
        self.card.close_fb(self.id)?;
        Ok(std::mem::take(&mut self.id))
    }

    pub fn new(card: &drm::Card, description: drm::Framebuffer) -> std::io::Result<Self> {
        Ok(Self {
            card: card.clone(),
            id: card.add_fb2(description)?,
        })
    }
}

impl Drop for OwnedFramebuffer {
    fn drop(&mut self) {
        if self.id != 0 {
            let _ = self.card.remove_fb(self.id);
        }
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
    /// Never reuse a greeter allocation. Clear padding and any page tail too.
    pub(super) fn black(plan: &Plan) -> Result<OwnedFramebuffer> {
        let format = plan
            .color
            .hdr
            .as_ref()
            .map_or(super::plan::FORMAT, |hdr| hdr.format);
        let mut buffer = Self::new(plan, format)?;
        let Pixels::Scanout { map, .. } = &mut buffer.target else {
            unreachable!()
        };
        map.bytes_mut().fill(0);
        Ok(buffer.fb)
    }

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
        state.render.sdr_output.is_none()
            && (self.format == drm::XR30) == state.render.output_color.is_some()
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

        let copied = gpu.core.copy_mirror(&mut target, self.damage.iter())?;
        self.damage.clear();

        Ok(copied)
    }

    fn paint_indicator(&mut self, state: &State) {
        for &strip in &state.capture.indicator.strips {
            let pixel = strip.pixel(
                state.render.output_color.is_some(),
                self.format == drm::XR30,
            );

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

    fn copy_shm(&mut self, frame: &DirectPresent) {
        if self.damage.is_empty() {
            return;
        }

        let buffer = frame.shm();
        let Ok(source) = buffer.read_mapping() else {
            frame.fault();
            return;
        };
        let Pixels::Scanout { map, .. } = &mut self.target else {
            unreachable!()
        };

        for rect in self.damage.iter() {
            let x = rect.x as usize * 4;
            let y = rect.y as usize;
            let width = rect.w as usize * 4;
            let rows = map.bytes_mut()[y * self.pitch..]
                .chunks_exact_mut(self.pitch)
                .take(rect.h as usize)
                .map(|row| [&mut row[x..x + width], &mut [][..], &mut [][..]]);
            if !source.scatter_rows(
                &*buffer.file,
                buffer.offset + y * buffer.stride + x,
                buffer.stride,
                width,
                rows,
            ) {
                frame.fault();
                break;
            }
        }
    }

    /// Copies the presented client buffer in, then draws the veil, share indicator and
    /// `cursor` sprite over it (no plane carries them).
    pub(super) fn paint(&mut self, s: &mut State, cursor: Option<Rect>) -> Result<()> {
        self.gauge.painted();
        let Some(frame) = &s.presented else {
            return Err("a dumb buffer copies only a presented client buffer".into());
        };

        if !frame.is_shm() {
            self.copy_dmabuf(frame);
        } else {
            self.copy_shm(frame);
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
        let ten_bit = s.render.output_color.is_some() || self.format == drm::XR30;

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

            match &s.render.output_color {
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
        use crate::session::idle::{shade_rgb, shade_xr30};

        for damage in self.damage.iter() {
            for (area, alpha) in state.veil_areas(damage) {
                for y in area.y..area.y + area.h {
                    let start = (y * state.w + area.x) as usize;
                    let end = start + area.w as usize;

                    if self.format == drm::XR30 {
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
