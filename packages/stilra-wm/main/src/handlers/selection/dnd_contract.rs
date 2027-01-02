//! What a drag asks of its offers and of an attached toplevel, and the cursor that shows the answer.

use crate::state::contracts::SeatCursorShapeState as _;
use crate::state::{State, Surface};
use wayland_protocols::wp::cursor_shape::v1::server::wp_cursor_shape_device_v1::Shape;
use wayland_server::Resource;
use wayland_server::protocol::{
    wl_data_device_manager::DndAction, wl_data_offer::WlDataOffer, wl_data_source::WlDataSource,
};
use wm_seat_model::grab::Grab;
use wm_shell_model::selection::Attachment;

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

/// Where a toplevel attached to a drag is.
pub(super) trait AttachedSurface {
    fn surface<'a>(&self, state: &'a State) -> Option<&'a Surface>;
}

/// Valid from attachment through the next map, and invalid after its unmap.
pub(super) fn generation(surface: &Surface) -> u64 {
    surface
        .map_generation
        .wrapping_sub(u64::from(surface.mapped))
}

impl AttachedSurface for Attachment {
    fn surface<'a>(&self, state: &'a State) -> Option<&'a Surface> {
        state.surfaces.iter().find(|surface| {
            surface.window.toplevel.as_ref() == Some(&self.top)
                && self.top.is_alive()
                && generation(surface) == self.generation
        })
    }
}

/// The cursor follows what the drag's offer would do.
pub(super) fn update_dnd_cursor(state: &mut State) {
    let Some(drag) = state.selection.drag_drop.as_ref() else {
        return;
    };

    if !matches!(drag.grab, Grab::Pointer(_)) || drag.source.is_none() || drag.moving.is_some() {
        return;
    }

    let action = drag
        .target
        .as_ref()
        .and_then(|target| target.offer.as_ref())
        .filter(|offer| offer.is_alive())
        .map(DragOfferOps::drag_action);

    let shape = match action {
        Some(DndAction::Copy) => Shape::Copy,
        Some(DndAction::Move) => Shape::Move,
        Some(DndAction::Ask) => Shape::DndAsk,
        _ => Shape::NoDrop,
    };

    state.set_cursor_shape(shape as u32);
}
