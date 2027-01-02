//! The tile drop preview of a floating drag and the key that toggles it.
use wm_anim::preview::AnimationPreviewState as _;
use wm_core_api::keymap::SHIFT;
use wm_state::State;
use wm_window::outputs::output_at;

pub trait DragPreviewState {
    fn tile_key_held(&self) -> bool;
    fn update_tile_preview_key(&mut self);
    fn cancel_tile_preview(&mut self) -> bool;
    fn refresh_tile_preview(&mut self);
}

impl DragPreviewState for State {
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
        let current = self.drag.as_mut().expect("a drag is active, checked above");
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

        self.drag
            .as_mut()
            .expect("a drag is active, checked above")
            .placement
            .target = target;

        if target != drag.placement.target {
            self.show_tile_preview(target);
        }
    }
}
