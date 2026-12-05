//! One screenshot in flight: who asked, and how far the capture got.
use crate::{capture::Key, grants::source::Selection, slot::SlotPixels};
use shared_dbus::Message;

/// Who gets the result.
pub(super) enum Origin {
    /// A Screenshot call; `handle` is its Request object path.
    Request { call: Box<Message>, handle: String },
    /// The Print key: the file is the only result.
    Print,
}

pub(super) enum Stage {
    /// The picker is open (D-Bus calls only; Print jobs start after the pick).
    Picking,
    /// Waiting for wm's topology to resolve the choice; `None`: first output.
    Locating(Option<Selection>),
    /// The still session is created; waiting for wm's format offer.
    Negotiating,
    /// The pool is requested; waiting for its slot.
    Pooling,
    /// The slot is armed; waiting for the frame.
    Capturing,
    /// The worker thread encodes and writes the file.
    Saving,
}

/// What wm offered for the still session.
#[derive(Default)]
pub(super) struct Offer {
    pub(super) fourcc: Option<u32>,
    pub(super) max_width: u32,
    pub(super) max_height: u32,
}

pub(super) struct Job {
    /// Picker ticket (D-Bus calls) and wm capture key.
    pub(super) key: Key,
    pub(super) origin: Origin,
    pub(super) app_id: String,
    pub(super) stage: Stage,
    pub(super) offer: Offer,
    pub(super) slot: Option<SlotPixels>,
}

impl Job {
    pub(super) fn new(key: Key, origin: Origin, app_id: String, stage: Stage) -> Self {
        Self {
            key,
            origin,
            app_id,
            stage,
            offer: Offer::default(),
            slot: None,
        }
    }
}
