pub(super) mod data_control;
pub(super) mod data_device;
pub(crate) mod dnd;
pub(crate) mod dnd_grab;
pub(super) mod dnd_offer;
pub(super) mod ext_data_control;
pub(super) mod primary_selection;
pub(super) mod toplevel_drag;
pub(super) mod wlr_data_control;

use wm_seat_model::mimes;

/// The clipboards and the drag in progress between clients.
#[derive(Default)]
pub(crate) struct Selection {
    pub(crate) clipboard: super::Clipboard,
    pub(crate) drag_drop: Option<dnd::DragDrop>,
}
