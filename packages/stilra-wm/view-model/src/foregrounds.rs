//! The parts of the SDR draws above a native HDR image that use their own textures.
use crate::coverage::Coverage;
use wm_core_api::layout::Rect;

#[derive(Default)]
pub struct Foregrounds {
    slots: Vec<(u32, Coverage)>,
    used: usize,
}

impl Foregrounds {
    pub fn clear(&mut self) {
        self.used = 0;
    }

    pub fn get(&self, id: u32) -> Option<&Coverage> {
        self.slots[..self.used]
            .iter()
            .find(|(key, _)| *key == id)
            .map(|(_, pieces)| pieces)
    }

    pub fn add(&mut self, id: u32, area: Rect, native: Rect) -> bool {
        let cut = native.clip(area);
        if cut.is_empty() {
            return true;
        }

        let index = self.slots[..self.used]
            .iter()
            .position(|(known, _)| *known == id)
            .unwrap_or_else(|| {
                if self.slots.len() == self.used {
                    self.slots.push(Default::default());
                }

                let index = self.used;
                self.used += 1;
                self.slots[index].0 = id;
                self.slots[index].1.clear();
                index
            });
        self.slots[index].1.cut(area, cut)
    }
}
