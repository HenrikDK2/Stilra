use super::{Pixels, Plan, plan::Result};
use crate::{render::Damage, state::State};
use stilra_sys::drm;
use wm_core::layout::Rect;

pub(super) struct Buffer {
    pub(super) fb: u32,
    pitch: usize,
    format: u32,
    target: Pixels,
    pub(super) damage: Damage,
}

impl Buffer {
    pub(super) fn new(plan: &Plan, format: u32) -> Result<Self> {
        let (w, h) = (u32::from(plan.mode.hdisplay), u32::from(plan.mode.vdisplay));
        let dumb = plan.card.create_dumb(w, h, 32)?;
        let pitch = dumb.pitch();

        if pitch % 4 != 0 || pitch / 4 < w || dumb.size() < u64::from(pitch) * u64::from(h) {
            return Err("invalid dumb buffer layout".into());
        }

        let fb = plan.card.add_fb2(drm::Framebuffer {
            width: w,
            height: h,
            pixel_format: format,
            handles: [dumb.handle(), 0, 0, 0],
            pitches: [pitch, 0, 0, 0],
            ..Default::default()
        })?;
        let mut damage = Damage::new(w as i32, h as i32);
        damage.add(Rect::new(0, 0, w as i32, h as i32));

        Ok(Self {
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
        (self.format == drm::XR30) == state.output_color.is_some()
    }

    #[expect(
        clippy::excessive_nesting,
        reason = "quality backlog: flatten nested branches"
    )]
    pub(super) fn paint(&mut self, s: &mut State, cursor: Option<Rect>) -> Result<()> {
        if let Some(frame) = &s.presented {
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

                        for (pixel, &[b, g, r, _]) in
                            row.iter_mut().zip(s.frame[from..].as_chunks::<4>().0)
                        {
                            *pixel = expand(r) << 20 | expand(g) << 10 | expand(b);
                        }

                        continue;
                    }

                    self.target.write(
                        y as usize * self.pitch + 4 * r.x as usize,
                        &s.frame[from..from + 4 * r.w as usize],
                    )?
                }
            }
        }

        self.damage.clear();
        let Some(cursor) = cursor else { return Ok(()) };
        let cursor = cursor.clip(s.bounds());
        let white = s
            .output_color
            .as_ref()
            .map_or(u32::MAX, |o| o.cursor_white());
        let mut row = [255; 48];

        if s.output_color.is_some() {
            for word in row.as_chunks_mut::<4>().0 {
                *word = white.to_le_bytes();
            }
        }

        for y in 0..cursor.h {
            let width = cursor.w.min(1 + y / 2) as usize;
            let offset = (cursor.y + y) as usize * self.pitch + cursor.x as usize * 4;
            self.target.write(offset, &row[..width * 4])?;
            self.target.write(offset, &[0; 4])?;
        }

        self.damage.add(cursor);

        Ok(())
    }
}

pub(super) fn cursor_image(card: &drm::Card) -> Result<u32> {
    let mut dumb = card.create_dumb(64, 64, 32)?;
    let pitch = dumb.pitch();
    {
        let mut map = dumb.map()?;

        for y in 0..64 {
            let mut row = [0; 256];

            if y < 20 {
                for x in 0..=y / 2 {
                    let c = if x == 0 || x == y / 2 { 0 } else { 255 };
                    row[4 * x..4 * x + 4].copy_from_slice(&[c, c, c, 255])
                }
            }

            map.write(y * pitch as usize, &row)?
        }
    }

    Ok(card.add_fb2(drm::Framebuffer {
        width: 64,
        height: 64,
        pixel_format: u32::from_le_bytes(*b"AR24"),
        handles: [dumb.handle(), 0, 0, 0],
        pitches: [pitch, 0, 0, 0],
        ..Default::default()
    })?)
}
