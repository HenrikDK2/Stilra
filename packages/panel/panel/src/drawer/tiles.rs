use super::CONTROLS;
use std::ops::Range;

/// Slots of the toggle grid, slider rows and the rest, in `CONTROLS` order.
pub const TOGGLES: Range<usize> = 0..6;
pub const SLIDERS: Range<usize> = 6..8;
pub const MEDIA: usize = 8;
pub const NOTIFICATIONS: usize = 9;
pub const SYSTEM: usize = 10;

/// Which drawer tiles currently exist. A slot index stays the tile's identity
/// (values, dirty bits, hover); hidden slots take no layout space.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tiles {
    shown: [bool; CONTROLS.len()],
}

impl Tiles {
    pub fn all() -> Self {
        Self {
            shown: [true; CONTROLS.len()],
        }
    }

    pub fn shown(&self, slot: usize) -> bool {
        self.shown[slot]
    }

    /// Visible slots in order.
    pub fn slots(&self) -> impl Iterator<Item = usize> + '_ {
        (0..CONTROLS.len()).filter(|&slot| self.shown[slot])
    }

    /// Visible slots inside `group`.
    pub fn count(&self, group: Range<usize>) -> usize {
        group.filter(|&slot| self.shown[slot]).count()
    }

    /// Position of `slot` among the visible slots of `group`.
    pub fn rank(&self, group: Range<usize>, slot: usize) -> usize {
        self.count(group.start..slot)
    }

    /// Next visible slot after `from`, wrapping; the first when nothing has focus.
    pub fn next(&self, from: Option<usize>) -> Option<usize> {
        let first = self.slots().next()?;

        match from {
            None => Some(first),
            Some(at) => Some(self.slots().find(|&slot| slot > at).unwrap_or(first)),
        }
    }

    /// Previous visible slot before `from`, stopping at the first.
    pub fn previous(&self, from: Option<usize>) -> Option<usize> {
        let first = self.slots().next()?;

        match from {
            None => Some(first),
            Some(at) => Some(
                self.slots()
                    .take_while(|&slot| slot < at)
                    .last()
                    .unwrap_or(first),
            ),
        }
    }
}
