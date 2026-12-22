mod neutral;

pub(super) use neutral::Record;

use super::dumb_gauge::DumbGauge;
use super::{Pixels, Plan, plan::Result};
use crate::{
    render::{Damage, direct::DirectPresent},
    state::State,
};

use crate::render::sprite::{blend_xr30_row, expand_xr30};

use stilra_sys_display::drm;
use wm_core::layout::Rect;
use wm_core::sprite::{blend_row, sprite_rect};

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

/// The DRM allocation behind a [`Buffer`]; absent while the buffer is released.
struct Live {
    fb: OwnedFramebuffer,
    pitch: usize,
    target: Pixels,
    gauge: DumbGauge,
}

pub(super) struct Buffer {
    live: Option<Live>,
    format: u32,
    bounds: Rect,
    pub(super) damage: Damage,
    neutral: Record,
}

impl Buffer {
    pub(super) fn new(plan: &Plan, format: u32) -> Result<Self> {
        let mut buffer = Self::empty(plan, format);
        buffer.ensure(plan)?;
        Ok(buffer)
    }

    /// The two scanout buffers. Slot 1 waits until a dumb frame needs it when
    /// `kms-dumb-lazy` is on; slot 0 stays eager because the modeset request needs it.
    pub(super) fn pair(plan: &Plan, format: u32) -> Result<[Self; 2]> {
        // opt-switch: owner=lead since=2026-12-16
        let second = if stilra_sys::opt!("kms-dumb-lazy") {
            stilra_sys::opt_active!("kms-dumb-lazy");
            Self::empty(plan, format)
        } else {
            Self::new(plan, format)?
        };

        Ok([Self::new(plan, format)?, second])
    }

    fn empty(plan: &Plan, format: u32) -> Self {
        let (w, h) = (i32::from(plan.mode.hdisplay), i32::from(plan.mode.vdisplay));

        Self {
            live: None,
            format,
            bounds: Rect::new(0, 0, w, h),
            damage: Damage::new(w, h),
            neutral: Record::default(),
        }
    }

    /// The framebuffer id, 0 while released (a GPU frame replaces it on the plane).
    pub(super) fn fb_id(&self) -> u32 {
        self.live.as_ref().map_or(0, |live| live.fb.id)
    }

    /// Frees the allocation; the next `ensure` repaints it whole. Call only when no
    /// request or flip shows or queues this framebuffer.
    pub(super) fn release(&mut self) {
        if self.live.take().is_some() {
            self.damage.add(self.bounds);
        }
        self.neutral = Record::default();
    }

    /// Allocates the buffer when released, damaged whole.
    pub(super) fn ensure(&mut self, plan: &Plan) -> Result<()> {
        if self.live.is_some() {
            return Ok(());
        }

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
                pixel_format: self.format,
                handles: [dumb.handle(), 0, 0, 0],
                pitches: [pitch, 0, 0, 0],
                ..Default::default()
            },
        )?;
        let mut damage = Damage::new(w as i32, h as i32);
        damage.add(Rect::new(0, 0, w as i32, h as i32));

        self.live = Some(Live {
            gauge: DumbGauge::new(dumb.size()),
            fb,
            pitch: pitch as usize,
            target: Pixels::Scanout {
                map: dumb.into_mapping()?,
                width: w as usize,
                stride: pitch as usize / 4,
            },
        });
        self.damage = damage;

        Ok(())
    }

    fn live(&mut self) -> &mut Live {
        self.live.as_mut().expect("dumb buffer ensured before use")
    }

    pub(super) fn matches_output(&self, state: &State) -> bool {
        state.render.sdr_output.is_none()
            && (self.format == drm::XR30) == state.render.output_color.is_some()
    }

    /// Copies this buffer's damage from the Vulkan frame's mirror (`State::gpu_compose_dumb`
    /// composed it, cursor and indicator included); returns the pixels copied.
    pub(super) fn paint_mirror(
        &mut self,
        gpu: &crate::gpu::Renderer,
        overlays: bool,
    ) -> Result<u64> {
        let base = self.neutral.begin(self.covered());
        let (live, damage) = (self.live.as_mut().expect("ensured"), &mut self.damage);
        live.gauge.painted();
        let Pixels::Scanout { map, .. } = &mut live.target else {
            unreachable!()
        };

        let mut target = crate::gpu::DumbTarget {
            bytes: map.bytes_mut(),
            pitch: live.pitch,
            ten_bit: self.format == drm::XR30,
        };

        let copied = gpu.core.copy_mirror(&mut target, damage.iter())?;
        damage.clear();
        self.neutral.end(base, true, overlays);

        Ok(copied)
    }

    fn paint_indicator(&mut self, state: &State) {
        let format = self.format;
        let live = self.live();
        for &strip in &state.capture.indicator.strips {
            let pixel = strip.pixel(state.render.output_color.is_some(), format == drm::XR30);

            for (offset, width) in strip.rows(state.drawn_area(), state.drawn_area().w) {
                live.target[offset..offset + width].fill(pixel);
            }
        }
    }

    /// Copies a presented dma-buf into this buffer. Damage reaches here only when the
    /// scanout request could not put the dma-buf on the primary plane (`Session::scan_out`
    /// clears it otherwise). A GPU dma-buf has no CPU view: the buffer keeps its old
    /// pixels for this frame, and the next frame composes the surface once the Vulkan
    /// import lands (`State::restore_lease`).
    fn copy_dmabuf(&mut self, frame: &DirectPresent) -> bool {
        let Self { live, damage, .. } = self;
        let live = live.as_mut().expect("ensured");
        let pitch = live.pitch;
        let Pixels::Scanout { map, .. } = &mut live.target else {
            unreachable!()
        };

        let Some(source) = frame.source() else {
            return damage.is_empty();
        };

        let bytes = map.bytes_mut();

        for r in damage.iter() {
            let start = r.y as usize * pitch + r.x as usize * 4;
            let width = r.w as usize * 4;
            let origin = (r.x as usize, r.y as usize);

            if !source.copy_rows(origin, &mut bytes[start..], pitch, width, r.h as usize) {
                frame.fault();
                return false;
            }
        }
        true
    }

    fn copy_shm(&mut self, frame: &DirectPresent) -> bool {
        if self.damage.is_empty() {
            return true;
        }

        let buffer = frame.shm();
        let Ok(source) = buffer.read_mapping() else {
            frame.fault();
            return false;
        };
        let Self { live, damage, .. } = self;
        let live = live.as_mut().expect("ensured");
        let pitch = live.pitch;
        let Pixels::Scanout { map, .. } = &mut live.target else {
            unreachable!()
        };

        for rect in damage.iter() {
            let x = rect.x as usize * 4;
            let y = rect.y as usize;
            let width = rect.w as usize * 4;
            let rows = map.bytes_mut()[y * pitch..]
                .chunks_exact_mut(pitch)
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
                return false;
            }
        }
        true
    }

    /// Copies the presented client buffer in, then draws the veil, share indicator and
    /// `cursor` sprite over it (no plane carries them).
    pub(super) fn paint(&mut self, s: &mut State, cursor: Option<Rect>) -> Result<()> {
        self.live().gauge.painted();
        let Some(frame) = &s.direct.presented else {
            return Err("a dumb buffer copies only a presented client buffer".into());
        };

        let base = self.neutral.begin(self.covered());
        let complete = if !frame.is_shm() {
            self.copy_dmabuf(frame)
        } else {
            self.copy_shm(frame)
        };
        let indicator = !s.capture.indicator.strips.is_empty();
        self.neutral
            .end(base, complete, indicator || cursor.is_some());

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

        let image = s.pointer.cursor.image();
        let sprite = s.on_monitor(sprite_rect(pointer, image));
        let area = s.on_monitor(s.drawn_area());
        let shown = sprite.clip(area);
        let ten_bit = s.render.output_color.is_some() || self.format == drm::XR30;

        for y in shown.y..shown.y + shown.h {
            // Logical scanline index; the target maps it through its pitch.
            let start = (y * area.w + shown.x) as usize;
            let pixels = &mut self.live().target[start..start + shown.w as usize];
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

        let Self {
            live,
            damage,
            format,
            ..
        } = self;
        let live = live.as_mut().expect("ensured");

        for damage in damage.iter() {
            for (area, alpha) in state.veil_areas(state.on_desktop(damage)) {
                let area = state.on_monitor(area);

                for y in area.y..area.y + area.h {
                    let start = (y * state.drawn_area().w + area.x) as usize;
                    let end = start + area.w as usize;

                    if *format == drm::XR30 {
                        shade_xr30(&mut live.target[start..end], alpha);
                    } else if let Pixels::Scanout { map, .. } = &mut live.target {
                        let start = y as usize * live.pitch + area.x as usize * 4;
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
