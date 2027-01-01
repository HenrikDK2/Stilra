//! Protocols that let a focused client own input, as games and virtual machines need:
//! keyboard shortcut inhibitors (`inhibit.rs`), pointer locks and confinement
//! (`constraints.rs`) and relative pointer motion (`relative.rs`).

mod constraints;
mod inhibit;
mod relative;

#[cfg(feature = "unit-tests")]
mod geometry_tests;
#[cfg(feature = "unit-tests")]
mod tests;

use crate::handlers::*;

pub fn register(display: &DisplayHandle) {
    inhibit::register(display);

    constraints::register(display);
    relative::register(display);
}

use crate::state::contracts::SeatInputLockState as _;
