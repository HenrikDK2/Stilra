use super::Area;
use super::Canvas;
use super::staging::Staging;

/// The persistent mirror and what the next submission copies into it.
/// Texture, viewport and clip of one pointer sprite.
pub type Sprite = (u32, Area, Area);

#[derive(Default)]
pub struct Mirror {
    pub staging: Option<Staging>,
    /// Whether at least one full copy into `staging` has been submitted.
    pub ready: bool,
    /// Regions this submission copies; empty: the mirror is not read this frame.
    pub regions: Vec<Area>,
    /// The mirror holds PQ codes (HDR output) rather than BGRA pixels.
    pub codes: bool,
    /// Pointer sprites the SDR display pass blits: texture, viewport, clip.
    pub sprites: Vec<Sprite>,
}

impl Mirror {
    #[inline]
    pub fn rewind(&mut self) {
        self.regions.clear();
        self.sprites.clear();
    }
}

impl Canvas {
    /// Drops the mirror; the next `mirror_output` copies a whole frame again.
    #[inline]
    pub fn drop_mirror(&mut self) {
        let mirror = std::mem::take(&mut self.mirror);
        if self.slot.queued() && !self.slot.confirmed() && mirror.ready {
            self.slot.retired_outputs.get_mut().push(Box::new(mirror));
        }
    }
}
