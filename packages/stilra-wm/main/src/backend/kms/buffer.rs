use crate::render::views::frame::ViewsFrameState as _;
use crate::session::idle::veil::IdleVeilState as _;
mod neutral;

use wm_commit_model::direct::Pixel;
pub(super) use wm_scanout_model::buffer::{Buffer, OwnedFramebuffer, Record};

use super::Pixels;
use super::plan::Result;
use crate::render::direct::DirectPresent;
use crate::state::State;

use crate::render::sprite::{blend_xr30_row, expand_xr30};

use stilra_sys_display::drm;
use wm_core::layout::Rect;
use wm_core::sprite::{blend_row, sprite_rect};

/// Painting a [`Buffer`] from compositor state.
pub(super) trait BufferPaint {
    fn matches_output(&self, state: &State) -> bool;

    /// Copies this buffer's damage from the Vulkan frame's mirror (`State::gpu_compose_dumb`
    /// composed it, cursor and indicator included); returns the pixels copied.
    fn paint_mirror(&mut self, gpu: &crate::gpu::Renderer, overlays: bool) -> Result<u64>;

    fn paint_indicator(&mut self, state: &State);

    /// Copies a presented dma-buf into this buffer. Damage reaches here only when the
    /// scanout request could not put the dma-buf on the primary plane (`Session::scan_out`
    /// clears it otherwise). A GPU dma-buf has no CPU view: the buffer keeps its old
    /// pixels for this frame, and the next frame composes the surface once the Vulkan
    /// import lands (`State::restore_lease`).
    fn copy_dmabuf(&mut self, frame: &DirectPresent) -> bool;

    fn copy_shm(&mut self, frame: &DirectPresent) -> bool;

    /// Copies the presented client buffer in, then draws the veil, share indicator and
    /// `cursor` sprite over it (no plane carries them).
    fn paint(&mut self, state: &mut State, cursor: Option<Rect>) -> Result<()>;

    fn shade(&mut self, state: &State);
}

impl BufferPaint for Buffer {
    fn matches_output(&self, state: &State) -> bool {
        state.render.sdr_output.is_none()
            && (self.format == drm::XR30) == state.render.output_color.is_some()
    }

    fn paint_mirror(&mut self, gpu: &crate::gpu::Renderer, overlays: bool) -> Result<u64> {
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
            let origin = Pixel {
                x: r.x as usize,
                y: r.y as usize,
            };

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

    fn paint(&mut self, state: &mut State, cursor: Option<Rect>) -> Result<()> {
        self.live().gauge.painted();
        let Some(frame) = &state.direct.presented else {
            return Err("a dumb buffer copies only a presented client buffer".into());
        };

        let base = self.neutral.begin(self.covered());
        let complete = if !frame.is_shm() {
            self.copy_dmabuf(frame)
        } else {
            self.copy_shm(frame)
        };

        let indicator = !state.capture.indicator.strips.is_empty();
        self.neutral
            .end(base, complete, indicator || cursor.is_some());

        if state.veil_active() {
            self.shade(state);
        }

        self.paint_indicator(state);
        self.damage.clear();
        let cursor = cursor.filter(|pointer| {
            !state.veil_active()
                || state
                    .veil_areas(Rect::new(pointer.x, pointer.y, 1, 1))
                    .all(|(_, alpha)| alpha != 255)
        });
        let Some(pointer) = cursor else { return Ok(()) };

        let image = state.pointer.cursor.image();
        let sprite = state.on_monitor(sprite_rect(pointer, image));
        let area = state.on_monitor(state.drawn_area());
        let shown = sprite.clip(area);
        let ten_bit = state.render.output_color.is_some() || self.format == drm::XR30;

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

            match &state.render.output_color {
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
