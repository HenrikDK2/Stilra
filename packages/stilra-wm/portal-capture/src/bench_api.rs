//! The frame path's bookkeeping, driven without wm or PipeWire, for the
//! portal's benches and allocation tests.
use crate::stream::{
    damage::Damage,
    slots::{Pacer, Slots},
};

use stilra_pipewire::meta::Region;

/// The slot, damage and pacing bookkeeping of one delivered frame.
pub struct FrameCycle {
    slots: Slots,
    damage: Damage,
    pacer: Pacer,
    last: Option<u32>,
    now_ns: u64,
}

impl Default for FrameCycle {
    fn default() -> Self {
        Self {
            slots: Slots::new(0).reoffered(4, true),
            damage: Damage::default(),
            pacer: Pacer::new(60, 144),
            last: None,
            now_ns: 0,
        }
    }
}

impl FrameCycle {
    pub fn frame(&mut self, rects: u32) -> usize {
        self.now_ns += 16_666_667;

        if self.pacer.arm_at(self.now_ns).is_some() {
            return 0;
        }

        let Some(slot) = self.slots.arm() else {
            return 0;
        };

        for index in 0..rects {
            self.damage.add(Region {
                x: index as i32 * 8,
                y: index as i32 * 4,
                width: 32,
                height: 16,
            });
        }

        self.slots.filled(slot);
        let count = self.damage.rects().len();
        self.damage.clear();
        self.pacer.frame(self.now_ns);
        self.slots.published(slot, self.last.replace(slot));

        count
    }
}
