//! Protocols that let a focused client own input, as games and virtual machines need:
//! keyboard shortcut inhibitors (`inhibit.rs`), pointer locks and confinement
//! (`constraints.rs`) and relative pointer motion (`relative.rs`).

pub mod constraints;
pub mod inhibit;
pub mod relative;

use crate::handlers::*;

pub fn register(display: &DisplayHandle) {
    inhibit::register(display);

    constraints::register(display);
    relative::register(display);
}

use wm_links::contracts::SeatInputLockState as _;
