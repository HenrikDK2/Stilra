use super::{
    Plan,
    plan::{FORMAT, Result},
};
use crate::{render::Damage, state::State};
use wm_core::layout::Rect;
use wm_sys::drm;

pub(super) struct Buffer {
    pub(super) fb: u32,
    pitch: usize,
    map: drm::DumbMapping<'static>,
    pub(super) damage: Damage,
}
impl Buffer {
    pub(super) fn new(plan: &Plan) -> Result<Self> {
        let (w, h) = (u32::from(plan.mode.hdisplay), u32::from(plan.mode.vdisplay));
        let dumb = plan.card.create_dumb(w, h, 32)?;
        let pitch = dumb.pitch();
        let fb = plan.card.add_fb2(drm::Framebuffer {
            width: w,
            height: h,
            pixel_format: FORMAT,
            handles: [dumb.handle(), 0, 0, 0],
            pitches: [pitch, 0, 0, 0],
            ..Default::default()
        })?;
        let mut damage = Damage::new(w as i32, h as i32);
        damage.add(Rect::new(0, 0, w as i32, h as i32));
        Ok(Self {
            fb,
            pitch: pitch as usize,
            map: dumb.into_mapping()?,
            damage,
        })
    }
    pub(super) fn paint(&mut self, s: &State, cursor: Option<Rect>) -> Result<()> {
        for r in self.damage.iter() {
            for y in r.y..r.y + r.h {
                let from = 4 * (y * s.w + r.x) as usize;
                self.map.write(
                    y as usize * self.pitch + 4 * r.x as usize,
                    &s.frame[from..from + 4 * r.w as usize],
                )?
            }
        }
        self.damage.clear();
        let Some(cursor) = cursor else { return Ok(()) };
        let cursor = cursor.clip(s.bounds());
        for y in 0..cursor.h {
            let width = cursor.w.min(1 + y / 2) as usize;
            let offset = (cursor.y + y) as usize * self.pitch + cursor.x as usize * 4;
            self.map.write(offset, &[255; 48][..width * 4])?;
            self.map.write(offset, &[0; 4])?;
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
