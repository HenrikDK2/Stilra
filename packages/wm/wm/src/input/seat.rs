//! `State.seat`: the input seat of `wm_input` plus the parts owned by protocol handlers.

/// Seat parts owned by protocol handlers (`seat.handlers`).
pub struct SeatHandlers {
    pub(crate) tablets: crate::handlers::tablet::Tablets,
    pub(crate) gestures: crate::handlers::pointer_gestures::Gestures,
    pub(crate) grab_press: Option<crate::handlers::dnd_grab::Press>,
}

pub type Seat = wm_input::Seat<SeatHandlers>;

pub(crate) fn new(keymap: std::fs::File, keymap_size: u32, binding_mod: u32) -> Seat {
    let handlers = SeatHandlers {
        tablets: Default::default(),
        gestures: Default::default(),
        grab_press: None,
    };

    Seat::new(keymap, keymap_size, binding_mod, handlers)
}
