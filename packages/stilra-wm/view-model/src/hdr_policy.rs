//! Which outputs run in HDR, and the SDR parts drawn above native HDR images that
//! the light pass replays. Deciding and painting them stay with the compositor.

use crate::coverage::Coverage;
use wm_core_api::layout::Rect;
use wm_kms_plan::plan::hdr::Auto;
use wm_settings::config::HdrMode;

#[derive(Default)]
pub struct Foregrounds {
    slots: Vec<(u32, Coverage)>,
    used: usize,
}

impl Foregrounds {
    #[inline]
    pub fn clear(&mut self) {
        self.used = 0;
    }

    #[inline]
    pub fn get(&self, id: u32) -> Option<&Coverage> {
        self.slots[..self.used]
            .iter()
            .find(|(key, _)| *key == id)
            .map(|(_, pieces)| pieces)
    }

    /// Adds the part of `native` that surface `id`, drawn at `area`, covers; false
    /// when its pieces cannot be kept.
    pub fn add(&mut self, id: u32, area: Rect, native: Rect) -> bool {
        let cut = native.clip(area);
        if cut.is_empty() {
            return true;
        }

        let index = self.slots[..self.used]
            .iter()
            .position(|(key, _)| *key == id)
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

/// Which outputs run in HDR, and the settings that decide it.
#[derive(Default)]
pub struct HdrPolicy {
    pub active: bool,
    pub foregrounds: Foregrounds,
    pub per_output: Option<bool>,
    /// `output NAME { hdr }` of the loaded config, kept for runtime re-evaluation.
    pub named: Vec<(String, HdrMode)>,
    /// `output { hdr }` of the loaded config: the mode of outputs without their own.
    pub global: Option<HdrMode>,
    /// `stilra hdr` runtime modes; they win over config until persisted or restart.
    pub overrides: Vec<(String, HdrMode)>,
    /// `hdr = auto` state of each output that has run it.
    pub auto: Vec<(String, Auto)>,
}
