//! A dumb scanout buffer, the framebuffer it owns and what of its picture a greeter
//! handoff may copy. The compositor paints it.
use crate::dumb_gauge::DumbGauge;
use stilra_sys_display::drm;
use wm_core_api::{damage::Damage, layout::Rect, pixels::Pixels};
use wm_kms_plan::plan::{FORMAT, Plan, Result};

/// Removes this framebuffer when its scanout allocation leaves the session.
pub struct OwnedFramebuffer {
    pub card: drm::Card,
    pub id: u32,
}

impl OwnedFramebuffer {
    pub fn close(mut self) -> std::io::Result<u32> {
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
        if self.id != 0
            && let Err(error) = self.card.remove_fb(self.id)
        {
            stilra_log::warn!("kms", "remove framebuffer {}: {error}", self.id);
        }
    }
}

/// The DRM allocation behind a [`Buffer`]; absent while the buffer is released.
pub struct Live {
    pub fb: OwnedFramebuffer,
    pub pitch: usize,
    pub target: Pixels,
    pub gauge: DumbGauge,
}

pub struct Buffer {
    pub live: Option<Live>,
    pub format: u32,
    pub bounds: Rect,
    pub damage: Damage,
    pub neutral: Record,
}

impl Buffer {
    pub fn new(plan: &Plan, format: u32) -> Result<Self> {
        let mut buffer = Self::empty(plan, format);
        buffer.ensure(plan)?;
        Ok(buffer)
    }

    /// The two scanout buffers. Slot 1 waits until a dumb frame needs it;
    /// slot 0 stays eager because the modeset request needs it.
    pub fn pair(plan: &Plan, format: u32) -> Result<[Self; 2]> {
        Ok([Self::new(plan, format)?, Self::empty(plan, format)])
    }

    pub fn empty(plan: &Plan, format: u32) -> Self {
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
    pub fn fb_id(&self) -> u32 {
        self.live.as_ref().map_or(0, |live| live.fb.id)
    }

    /// Frees the allocation; the next `ensure` repaints it whole. Call only when no
    /// request or flip shows or queues this framebuffer.
    pub fn release(&mut self) {
        if self.live.take().is_some() {
            self.damage.add(self.bounds);
        }
        self.neutral = Record::default();
    }

    /// Allocates the buffer when released, damaged whole.
    pub fn ensure(&mut self, plan: &Plan) -> Result<()> {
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

    pub fn live(&mut self) -> &mut Live {
        self.live.as_mut().expect("dumb buffer ensured before use")
    }
}

/// The pixels the plane shows, in the source buffer's own layout.
pub struct Image<'a> {
    pub format: u32,
    pub width: usize,
    pub height: usize,
    pub pitch: usize,
    pub bytes: &'a [u8],
}

/// Per buffer: `whole` while its pixels are one complete scene without the cursor
/// sprite or share indicator; `on_plane` while it is the last committed scanout.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Record {
    pub whole: bool,
    pub on_plane: bool,
}

impl Record {
    /// A paint starts: the result is whole only if the pixels left outside its
    /// damage were (`whole`), or the damage covers everything (`covered`).
    pub fn begin(&mut self, covered: bool) -> bool {
        let base = self.whole || covered;
        *self = Self::default();
        base
    }

    pub fn end(&mut self, base: bool, complete: bool, overlays: bool) {
        self.whole = base && complete && !overlays;
    }

    /// A frame was committed: `dumb` when `next` itself went on the plane.
    pub fn presented(buffers: &mut [Buffer; 2], next: usize, dumb: bool) {
        for (index, buffer) in buffers.iter_mut().enumerate() {
            let shown = dumb && index == next;
            buffer.neutral.whole &= dumb;
            buffer.neutral.on_plane = shown && buffer.neutral.whole && buffer.damage.is_empty();
        }
    }
}

impl Buffer {
    pub fn covered(&self) -> bool {
        self.damage.iter().any(|r| r == self.bounds)
    }

    /// The pixels of the frame the plane shows, if this buffer may hand them off.
    pub fn shown(&mut self) -> Option<Image<'_>> {
        let live = self.live.as_mut()?;
        if !self.neutral.on_plane || !self.damage.is_empty() {
            return None;
        }

        let Pixels::Scanout { map, .. } = &mut live.target else {
            return None;
        };

        Some(Image {
            format: self.format,
            width: self.bounds.w as usize,
            height: self.bounds.h as usize,
            pitch: live.pitch,
            bytes: &*map.bytes_mut(),
        })
    }

    /// A fresh allocation in `format`, never a reused greeter buffer; `fill`
    /// writes every byte, padding and page tail included.
    pub fn fresh(
        plan: &Plan,
        format: u32,
        fill: impl FnOnce(&mut [u8], usize) -> bool,
    ) -> Result<OwnedFramebuffer> {
        let mut live = Self::new(plan, format)?.live.take().expect("eager buffer");
        let pitch = live.pitch;
        let Pixels::Scanout { map, .. } = &mut live.target else {
            unreachable!()
        };
        if !fill(map.bytes_mut(), pitch) {
            return Err("neutral frame not written".into());
        }
        Ok(live.fb)
    }

    /// Never reuse a greeter allocation. Clear padding and any page tail too.
    pub fn black(plan: &Plan) -> Result<OwnedFramebuffer> {
        Self::fresh(plan, black_format(plan), |bytes, _| {
            bytes.fill(0);
            true
        })
    }
}

pub fn black_format(plan: &Plan) -> u32 {
    plan.color.hdr.as_ref().map_or(FORMAT, |hdr| hdr.format)
}

#[cfg(test)]
mod tests {
    use super::Record;

    #[test]
    fn overlays_and_skipped_copies_end_whole_pictures() {
        let mut record = Record::default();
        let base = record.begin(false);
        assert!(!base, "a partial paint of an unknown buffer is not whole");
        let base = record.begin(true);
        record.end(base, true, false);
        assert!(record.whole);
        let base = record.begin(false);
        record.end(base, true, false);
        assert!(record.whole, "partial damage keeps a whole picture whole");
        for (complete, overlays) in [(false, false), (true, true)] {
            let base = record.begin(false);
            record.end(base, complete, overlays);
            assert!(!record.whole);
            let base = record.begin(false);
            record.end(base, true, false);
            assert!(!record.whole, "only a full repaint makes it whole again");
            let base = record.begin(true);
            record.end(base, true, false);
            assert!(record.whole);
        }
    }
}
