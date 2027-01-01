//! `State.seat`: the input seat of `wm_input` plus the parts owned by protocol handlers.

/// Seat parts owned by protocol handlers (`seat.handlers`).
pub struct SeatHandlers {
    /// Fractional horizontal and vertical wheel steps per device, in 120ths.
    pub(crate) wheel_remainders: Vec<[i32; 2]>,
    pub(crate) virtual_input: wm_seat_model::sources::VirtualInput,
    pub(crate) ownership: wm_seat_model::sources::Ownership,
    pub(crate) tablets: crate::handlers::tablet::Tablets,
    pub(crate) gestures: crate::handlers::pointer_gestures::Gestures,
    pub(crate) grab_press: Option<crate::handlers::dnd_grab::Press>,
    pub(super) recorder: wm_seat_model::recorder::Recorder,
}

pub type Seat = wm_input::Seat<SeatHandlers>;

pub(crate) fn new(keymap: std::fs::File, keymap_size: u32, binding_mod: u32) -> Seat {
    let handlers = SeatHandlers {
        wheel_remainders: Vec::new(),
        virtual_input: Default::default(),
        ownership: Default::default(),
        tablets: Default::default(),
        gestures: Default::default(),
        grab_press: None,
        recorder: Default::default(),
    };

    Seat::new(keymap, keymap_size, binding_mod, handlers)
}
