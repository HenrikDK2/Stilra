//! Damage of the next frame, as wm reports it before `ready`: up to
//! [`MAX_RECTS`] rectangles, more collapse into one bounding box (the
//! VideoDamage meta holds 16 regions). Fixed storage, no allocation.
use stilra_pipewire::meta::Region;

pub const MAX_RECTS: usize = 16;

const EMPTY: Region = Region {
    x: 0,
    y: 0,
    width: 0,
    height: 0,
};

#[derive(Debug)]
pub struct Damage {
    rects: [Region; MAX_RECTS],
    count: usize,
}

impl Default for Damage {
    fn default() -> Self {
        Self {
            rects: [EMPTY; MAX_RECTS],
            count: 0,
        }
    }
}

impl Damage {
    pub fn add(&mut self, rect: Region) {
        if !rect.is_valid() {
            return;
        }

        if self.count < MAX_RECTS {
            self.rects[self.count] = rect;
            self.count += 1;
            return;
        }

        self.rects[0] = self.rects.iter().copied().fold(rect, Region::union);
        self.count = 1;
    }

    pub fn rects(&self) -> &[Region] {
        &self.rects[..self.count]
    }

    pub fn clear(&mut self) {
        self.count = 0;
    }
}
