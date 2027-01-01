//! A new `State.seat`.

use wm_seat_model::handlers::Seat;

pub fn new(keymap: std::fs::File, keymap_size: u32, binding_mod: u32) -> Seat {
    Seat::new(keymap, keymap_size, binding_mod, Default::default())
}
