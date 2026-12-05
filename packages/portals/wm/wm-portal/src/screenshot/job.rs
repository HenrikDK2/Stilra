//! One screenshot in flight: who asked, and how far the capture got.
use crate::{capture::Key, grants::source::Selection, slot::SlotPixels};
use stilra_dbus::Message;

/// Who gets the result.
pub(super) enum Origin {
    /// A Screenshot call; `handle` is its Request object path. `copy`: the call's
    /// `clipboard` option, the PNG also goes to the clipboard.
    Request {
        call: Box<Message>,
        handle: String,
        copy: bool,
    },
    /// The Print key: the file is the only result; the PNG also goes to the clipboard.
    Print,
    /// A PickColor call; `handle` is its Request object path. The still is
    /// never saved: the picker reads the pixel from it.
    Color { call: Box<Message>, handle: String },
}

impl Origin {
    /// Whether the PNG is also put on the clipboard.
    pub(super) fn copies(&self) -> bool {
        match self {
            Self::Request { copy, .. } => *copy,
            Self::Print => true,
            Self::Color { .. } => false,
        }
    }

    /// The Request object path of the call, if a call started the job.
    pub(super) fn handle(&self) -> Option<&str> {
        match self {
            Self::Request { handle, .. } | Self::Color { handle, .. } => Some(handle),
            Self::Print => None,
        }
    }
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
    /// Color pick: the frame is with the picker, the user has not clicked yet.
    Choosing,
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
