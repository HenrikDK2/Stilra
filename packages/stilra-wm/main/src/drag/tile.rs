use super::{Drag, State};
use crate::output::outputs::output_at;
use crate::render::animation::preview::AnimationPreviewState as _;
use crate::trace::Event;
use crate::window_management::arrange::ArrangeState as _;
use wm_core::keymap::SHIFT;
use wm_core::layout::Rect;

/// Drag tile behaviour of the compositor.
pub(crate) trait DragTileState {
    fn tile_key_held(&self) -> bool;
    fn update_tile_preview_key(&mut self);
    fn cancel_tile_preview(&mut self) -> bool;
    fn refresh_tile_preview(&mut self);
    fn finish_tile_drop(&mut self, drag: Drag) -> bool;
}

impl DragTileState for State {
    fn tile_key_held(&self) -> bool {
        self.seat.keys.tile_drag_key.map_or_else(
            || self.seat.mods[0] & SHIFT != 0,
            |key| self.seat.pressed[key as usize],
        )
    }

    fn update_tile_preview_key(&mut self) {
        if self.selection.drag_drop.is_some() {
            return;
        }

        let Some(drag) = self.drag.filter(|drag| !drag.resize && drag.button == 272) else {
            return;
        };

        let held = self.tile_key_held();
        let current = self.drag.as_mut().unwrap();
        current.placement.key_held = held;

        if held && !drag.placement.key_held {
            current.placement.enabled = !drag.placement.enabled && !self.session.lock.locked();
            self.refresh_tile_preview();
        }
    }

    fn cancel_tile_preview(&mut self) -> bool {
        let Some(drag) = self.drag.as_mut().filter(|drag| drag.placement.enabled) else {
            return false;
        };

        drag.placement.enabled = false;
        self.refresh_tile_preview();

        true
    }

    fn refresh_tile_preview(&mut self) {
        let Some(drag) = self.drag.filter(|drag| !drag.resize && drag.button == 272) else {
            self.show_tile_preview(None);
            return;
        };

        if !drag.placement.enabled && drag.placement.target.is_none() {
            return;
        }

        let (x, y) = self.pointer.hover.position;
        let target = if drag.placement.enabled
            && !self.session.lock.locked()
            && self.model.floating(drag.id)
        {
            self.model
                .tile_drop_at(output_at(self, (x, y)), x as i32, drag.placement.target)
        } else {
            None
        };
        self.drag.as_mut().unwrap().placement.target = target;

        if target != drag.placement.target {
            self.show_tile_preview(target);
        }
    }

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
