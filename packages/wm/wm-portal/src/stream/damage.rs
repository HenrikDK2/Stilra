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
        if rect.width == 0 || rect.height == 0 {
            return;
        }

        if self.count < MAX_RECTS {
            self.rects[self.count] = rect;
            self.count += 1;
            return;
        }

        let bounds = self
            .rects
            .iter()
            .fold(rect, |bounds, next| union(bounds, *next));

        self.rects[0] = bounds;
        self.count = 1;
    }

    pub fn rects(&self) -> &[Region] {
        &self.rects[..self.count]
    }

    pub fn clear(&mut self) {
        self.count = 0;
    }
}

fn union(first: Region, second: Region) -> Region {
    let left = first.x.min(second.x);
    let top = first.y.min(second.y);
    let right = (first.x + first.width as i32).max(second.x + second.width as i32);
    let bottom = (first.y + first.height as i32).max(second.y + second.height as i32);

    Region {
        x: left,
        y: top,
        width: (right - left) as u32,
        height: (bottom - top) as u32,
    }
}
