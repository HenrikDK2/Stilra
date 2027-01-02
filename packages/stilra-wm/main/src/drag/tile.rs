use crate::state::State;
use crate::trace::Event;
use crate::window_management::arrange::ArrangeState as _;
use wm_core::layout::Rect;
use wm_seat_model::drag::Drag;

/// Drag tile behaviour of the compositor.
pub(crate) trait DragTileState {
    fn finish_tile_drop(&mut self, drag: Drag) -> bool;
}

impl DragTileState for State {
    fn finish_tile_drop(&mut self, drag: Drag) -> bool {
        let Some(target) = drag.placement.target else {
            return false;
        };

        if !self.model.tile_drop(drag.id, target) {
            return false;
        }

        if let Some(surface) = self
            .surfaces
            .iter_mut()
            .find(|surface| surface.id == drag.id)
        {
            surface.window.prefer_size = false;
            surface.configures.sent = None;
            surface.window.anchor_buffer = (false, false);
            surface.window.resize_serial = None;
        }

        self.trace.push(Event::Float(drag.id, false));

        if let Some(Rect { x, y, w, h }) = self.model.rect(drag.id) {
            self.trace.push(Event::Text(
                format!("tile-drop {} {x} {y} {w} {h}", drag.id).into(),
            ));
        }

        self.arrange();

        true
    }
}
