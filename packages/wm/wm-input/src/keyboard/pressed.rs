//! The delivery evidence of each bound keyboard, with both IME stages represented.

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum KeyLane {
    #[default]
    Seat,
    Forwarded,
}

#[derive(Default)]
pub struct Pressed {
    lanes: [[u64; 12]; 2],
}

impl Pressed {
    pub fn held(&self, key: u32) -> bool {
        let slot = key as usize / 64;
        let mask = 1u64 << (key % 64);
        self.lanes.iter().any(|lane| lane[slot] & mask != 0)
    }

    pub fn changes(&self, key: u32, down: bool, lane: KeyLane) -> bool {
        let slot = key as usize / 64;
        let mask = 1u64 << (key % 64);
        if down {
            !self.held(key)
        } else {
            self.lanes[lane as usize][slot] & mask != 0
                && self.lanes[1 - lane as usize][slot] & mask == 0
        }
    }

    /// Records a lane's edge, returning whether the client sees a union edge.
    pub fn update(&mut self, key: u32, down: bool, lane: KeyLane) -> bool {
        let changed = self.changes(key, down, lane);
        let bits = &mut self.lanes[lane as usize][key as usize / 64];
        let mask = 1u64 << (key % 64);
        if down {
            *bits |= mask;
        } else {
            *bits &= !mask;
        }
        changed
    }
}
