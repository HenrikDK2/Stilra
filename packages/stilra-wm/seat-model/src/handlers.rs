//! Seat parts owned by protocol handlers (`seat.handlers`).

use crate::drag_press::Press;
use crate::sources::{Ownership, VirtualInput};
use crate::{gestures::Gestures, recorder::Recorder, tablet::Tablets};

/// The input seat of `wm_input` with the parts protocol handlers own.
pub type Seat = wm_input::Seat<SeatHandlers>;

#[derive(Default)]
pub struct SeatHandlers {
    /// Fractional horizontal and vertical wheel steps per device, in 120ths.
    pub wheel_remainders: Vec<[i32; 2]>,
    pub virtual_input: VirtualInput,
    pub ownership: Ownership,
    pub tablets: Tablets,
    pub gestures: Gestures,
    pub grab_press: Option<Press>,
    pub recorder: Recorder,
}
