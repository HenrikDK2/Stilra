//! What a drag asks of its offers and of an attached toplevel.

use crate::state::{State, Surface};
use wayland_server::protocol::{
    wl_data_device_manager::DndAction, wl_data_offer::WlDataOffer, wl_data_source::WlDataSource,
};

/// What a drag asks of the offers it hands out; `dnd_offer` implements it.
pub(super) trait DragOfferOps {
    /// The action agreed with an accepted offer, else none.
    fn drag_action(&self) -> DndAction;

    fn drag_drop(&self) -> bool;

    fn drag_leave(&self);

    fn drag_modifiers(&self, modifiers: u32);
}

/// Offers `source` on a data device; `dnd_offer` implements it.
pub(super) trait DragOfferDevice {
    fn create_drag_offer(&self, source: &WlDataSource) -> Option<WlDataOffer>;
}

/// Where a toplevel attached to a drag is; `toplevel_drag` implements it.
pub(super) trait AttachedSurface {
    fn surface<'a>(&self, state: &'a State) -> Option<&'a Surface>;
}
