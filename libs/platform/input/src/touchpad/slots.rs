//! Multitouch protocol B contact slots.

use crate::codes::*;

/// Contacts tracked at once; further slots are ignored.
pub(super) const MAX_SLOTS: usize = 5;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Contact {
    #[default]
    Finger,
    Thumb,
    /// Palm, edge contact or touch while typing.
    Rejected,
}

/// One finger on the pad, positions in device units.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Slot {
    pub active: bool,
    pub contact: Contact,
    /// Touched down since the last frame.
    pub fresh: bool,
    pub x: i32,
    pub y: i32,
    pub last_x: i32,
    pub last_y: i32,
    pub start_x: i32,
}

impl Slot {
    /// Counts as a finger for gestures.
    pub fn live(&self) -> bool {
        self.active && self.contact == Contact::Finger
    }
}

/// Slot table filled from `ABS_MT_*` records, read at each frame end.
#[derive(Debug)]
pub(super) struct Slots {
    pub items: [Slot; MAX_SLOTS],
    current: Option<usize>,
}

impl Default for Slots {
    /// The kernel starts at slot 0 and announces only changes.
    fn default() -> Self {
        Self {
            items: [Slot::default(); MAX_SLOTS],
            current: Some(0),
        }
    }
}

impl Slots {
    /// Applies one `EV_ABS` record; other axes are not contact state.
    pub fn absolute(&mut self, code: u16, value: i32) {
        if code == ABS_MT_SLOT {
            self.current = usize::try_from(value).ok().filter(|&slot| slot < MAX_SLOTS);

            return;
        }

        let Some(slot) = self.current.map(|index| &mut self.items[index]) else {
            return;
        };

        match code {
            ABS_MT_TRACKING_ID if value >= 0 => {
                *slot = Slot {
                    active: true,
                    fresh: true,
                    x: slot.x,
                    y: slot.y,
                    ..Slot::default()
                };
            }
            ABS_MT_TRACKING_ID => slot.active = false,
            ABS_MT_POSITION_X => slot.x = value,
            ABS_MT_POSITION_Y => slot.y = value,
            ABS_MT_TOOL_TYPE if value == MT_TOOL_PALM => slot.contact = Contact::Rejected,
            _ => {}
        }
    }

    pub fn live(&self) -> impl Iterator<Item = &Slot> {
        self.items.iter().filter(|slot| slot.live())
    }

    /// Makes the current positions the reference for the next frame's motion.
    pub fn reset_reference(&mut self) {
        for slot in &mut self.items {
            slot.last_x = slot.x;
            slot.last_y = slot.y;
        }
    }

    /// Average movement of live fingers since the reference, in device units.
    pub fn mean_motion(&self) -> (f64, f64) {
        let count = self.live().count().max(1) as f64;
        let (dx, dy) = self.live().fold((0i32, 0i32), |(dx, dy), slot| {
            (
                dx.saturating_add(slot.x.saturating_sub(slot.last_x)),
                dy.saturating_add(slot.y.saturating_sub(slot.last_y)),
            )
        });

        (f64::from(dx) / count, f64::from(dy) / count)
    }

    /// The two live fingers as `((x, y), (x, y))` in device units.
    pub fn pair(&self) -> Option<((f64, f64), (f64, f64))> {
        let mut fingers = self
            .live()
            .map(|slot| (f64::from(slot.x), f64::from(slot.y)));

        Some((fingers.next()?, fingers.next()?))
    }

    /// The same two fingers at the reference positions.
    pub fn reference_pair(&self) -> Option<((f64, f64), (f64, f64))> {
        let mut fingers = self
            .live()
            .map(|slot| (f64::from(slot.last_x), f64::from(slot.last_y)));

        Some((fingers.next()?, fingers.next()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_coordinates_saturate_instead_of_overflowing() {
        let mut slots = Slots::default();
        slots.items[0] = Slot {
            active: true,
            x: i32::MAX,
            y: i32::MAX,
            last_x: i32::MIN,
            last_y: i32::MIN,
            ..Slot::default()
        };

        let (dx, dy) = slots.mean_motion();
        assert!(dx > 0.0 && dy > 0.0);
    }

    #[test]
    fn protocol_b_reactivation_preserves_unchanged_coordinates() {
        let mut slots = Slots::default();
        slots.absolute(ABS_MT_TRACKING_ID, 1);
        slots.absolute(ABS_MT_POSITION_X, 320);
        slots.absolute(ABS_MT_POSITION_Y, 240);
        slots.absolute(ABS_MT_TRACKING_ID, -1);

        // Next contact lands at the exact same X, so kernel only sends Y.
        slots.absolute(ABS_MT_TRACKING_ID, 2);
        slots.absolute(ABS_MT_POSITION_Y, 250);
        assert!(slots.items[0].active);
        assert_eq!((slots.items[0].x, slots.items[0].y), (320, 250));
    }
}
