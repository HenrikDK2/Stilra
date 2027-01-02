use crate::drag::float::DragFloatState as _;
use crate::drag::preview::DragPreviewState as _;
use crate::drag::tile::DragTileState as _;
use crate::handlers::selection::dnd_grab::DndGrabState as _;
use crate::input::pointer::grab::PointerGrabState as _;
use crate::output::outputs::output_at;
use crate::profile::surfaces::ProfileSurfacesState as _;
use crate::render::animation::indicator::AnimationIndicatorState as _;
use crate::render::animation::preview::AnimationPreviewState as _;
use crate::state::contracts::SeatCursorShapeState as _;
use crate::state::contracts::SeatPointerGesturesState as _;
use crate::state::surface_outputs::SurfaceOutputsState as _;
use crate::state::{State, Surface};
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::arrange::configure::ArrangeConfigureSurface as _;
use crate::window_management::surface_scale::SurfaceScaleState as _;
use wayland_protocols::wp::cursor_shape::v1::server::wp_cursor_shape_device_v1::Shape;
use wm_core::floating::Grab;
use wm_focus::place::PlaceState as _;
use wm_focus::popup_place::PopupPlaceState as _;

pub(crate) mod float;
pub(crate) mod preview;

#[cfg(feature = "unit-tests")]
mod tests;
pub(crate) mod tile;

pub use wm_seat_model::drag::Drag;

/// Drag behaviour of the compositor.
pub trait DragState {
    fn cancel_unmapped_window_drag(&mut self);
    fn cancel_window_drag(&mut self, id: u32);
    fn holding_window_move(&self) -> bool;
    /// Keeps the existing move grab and its global pointer-to-window offset.
    fn switch_workspace(&mut self, target: usize);
    fn start_interactive(&mut self, id: u32, button: u32, resize: bool, consumed: bool);
    fn start_attached_move(
        &mut self,
        id: u32,
        button: u32,
        position: (i32, i32),
        offset: (i32, i32),
    );
    fn drag_button(&mut self, button: u32, down: bool) -> bool;
    fn drag_motion(&mut self, x: i32, y: i32) -> bool;
}

impl DragState for State {
    fn cancel_unmapped_window_drag(&mut self) {
        if let Some(drag) = self.drag
            && !self
                .surfaces
                .iter()
                .any(|surface| surface.id == drag.id && surface.mapped)
        {
            self.cancel_window_drag(drag.id);
        }
    }

    fn cancel_window_drag(&mut self, id: u32) {
        if self.drag.is_some_and(|drag| drag.id == id) {
            let drag = self.take_drag().expect("active window drag");
            self.show_tile_preview(None);

            if drag.consumed {
                self.set_cursor_shape(Shape::Default as u32);
            }
        }
    }

    fn holding_window_move(&self) -> bool {
        self.selection.drag_drop.is_none()
            && self
                .drag
                .is_some_and(|drag| !drag.resize && drag.button == 272)
    }

    fn switch_workspace(&mut self, target: usize) {
        if self.holding_window_move()
            && let Some(drag) = self.drag
            && self.model.switch_with_move(
                target,
                output_at(self, self.pointer.hover.position),
                drag.id,
            )
        {
            return;
        }

        self.model.switch(target);
    }

    fn start_interactive(&mut self, id: u32, button: u32, resize: bool, consumed: bool) {
        if self.session.lock.locked() {
            return;
        }

        let Some(old) = self.model.rect(id) else {
            return;
        };

        let (x, y) = (
            self.pointer.hover.position.0 as i32,
            self.pointer.hover.position.1 as i32,
        );
        let move_origin = (!resize && button == 272)
            .then(|| self.model.placed_tile(id))
            .flatten();

        // Floating acts on the focused monitor, and the press can be on another one.
        self.model.focus(id);

        if !resize {
            // A lifted window gives up its numbered slot so the rest re-tile.
            self.model.release_slot(id);
        }

        self.set_floating_at(id, true, Some((x, y)), move_origin);
        self.model.focus(id);

        if self.model.fullscreen(id) {
            self.model.toggle();
        }

        self.dirty.add(old);
        self.arrange();
        let geometry = Grab::new((x, y), old, self.model.rect(id).unwrap());
        let placement = wm_seat_model::drag::Placement::new(self.tile_key_held());
        self.set_drag(Drag {
            id,
            button,
            consumed,
            resize,
            edge: Default::default(),
            geometry,
            placement,
        });

        if consumed {
            self.pointer_leave();

            let shape = if !resize {
                Shape::Grabbing
            } else if geometry.left == geometry.top {
                Shape::NwseResize
            } else {
                Shape::NeswResize
            };
            self.set_cursor_shape(shape as u32);
        }

        self.refresh_tile_preview();
    }

    fn start_attached_move(
        &mut self,
        id: u32,
        button: u32,
        position: (i32, i32),
        offset: (i32, i32),
    ) {
        self.start_interactive(id, button, false, false);

        let border = self
            .surfaces
            .iter()
            .find(|surface| surface.id == id)
            .map_or_else(
                || crate::scale::border::width(self.focused_output_scale()),
                Surface::border_width,
            );
        if let Some(drag) = &mut self.drag
            && let Some(mut rect) = self.model.rect(id)
        {
            rect.x = position.0 - offset.0.clamp(0, rect.w) - border;
            rect.y = position.1 - offset.1.clamp(0, rect.h) - border;
            drag.geometry.rebase(position, rect);
        }
    }

    fn drag_button(&mut self, button: u32, down: bool) -> bool {
        let mask = match button {
            272 => 1,
            273 => 2,
            _ => 0,
        };

        if !down {
            let consumed = self.pointer.consumed_buttons & mask != 0;
            self.pointer.consumed_buttons &= !mask;

            self.seat.pressed_button.take_if(|(_, b, _)| *b == button);

            if self.drag.is_some_and(|d| d.button == button) {
                self.refresh_tile_preview();
                let d = self.take_drag().unwrap();
                self.show_tile_preview(None);

                if !d.resize && !self.finish_tile_drop(d) {
                    float::drop_on_output(self, d.id);
                }

                if d.consumed {
                    self.set_cursor_shape(Shape::Default as u32);
                    // A repoint without the window drag that just ended.
                    let (x, y) = self.pointer.hover.position;
                    if !self.update_pointer_dnd(0) && !self.drag_motion(x as i32, y as i32) {
                        self.route_pointer(0, true, None);
                    }
                }

                return d.consumed;
            }

            return consumed;
        }

        let Some(s) = self.surfaces.iter().find(|s| {
            Some(&s.obj) == self.pointer.hover.over.as_ref()
                && (s.window.toplevel.is_some() || s.x.window.is_some() && !s.x.floating)
        }) else {
            return false;
        };
        let id = s.id;

        if self.seat.mods[0] == self.seat.binding_mod && matches!(button, 272 | 273) {
            self.pointer.consumed_buttons |= mask;

            if self.drag.is_none() {
                self.start_interactive(id, button, button == 273, true);
            }

            return true;
        }

        // A click focuses any window; a floating one also rises on every click.
        if self.model.floating(id) || self.model.current() != Some(id) {
            if let Some(r) = s.rect {
                self.dirty.add(r);
            }

            self.pointer_focus(id);
            self.arrange();
        }

        self.seat.pressed_button = Some((id, button, self.serial));

        false
    }

    fn drag_motion(&mut self, x: i32, y: i32) -> bool {
        let Some(grab) = self.drag else { return false };
        if self.session.lock.locked() {
            self.cancel_window_drag(grab.id);
            return false;
        }
        let Some(surface) = self
            .surfaces
            .iter_mut()
            .find(|surface| surface.id == grab.id && surface.rect.is_some())
        else {
            return true;
        };
        let placed = grab.geometry.motion(
            grab.edge.point(x, y),
            grab.resize,
            surface.window.limits,
            surface.border_width(),
        );
        let old_buffer = surface.buffer_rect();
        let old_content = surface.content();

        if grab.resize {
            surface.window.anchor_buffer = (grab.geometry.left, grab.geometry.top);
            surface.window.prefer_size = false;
        }

        let before = self.model.rect(grab.id);

        if grab.resize {
            self.model.place(grab.id, placed);
        } else {
            let point = (f64::from(x), f64::from(y));
            let monitor = crate::output::outputs::index_at(&self.outputs, point);
            self.model.carry(grab.id, placed, monitor);
        }

        let wanted = self.model.rect(grab.id);
        let new = wanted.map(|placed| surface.tile(placed, true, surface.decoration.border));

        if surface.rect == new {
            if grab.resize
                && let Some(wanted) = wanted.filter(|_| wanted != before)
            {
                // A wanted size change can leave the committed tile untouched.
                // On one output only the toplevel configure then needs updating.
                if self.outputs.len() == 1
                    && surface.window.toplevel.is_some()
                    && surface.decoration.border
                {
                    surface.queue_arranged_toplevel(wanted, true, false);
                    self.cancel_workspace_swipe();
                } else {
                    self.arrange();
                }
            }
        } else {
            self.panel.dirty = true;
            self.x.windows_changed |= surface.x.window.is_some();
            let old = surface.rect.unwrap();
            let rect = new.unwrap();

            self.dirty
                .moved(surface, old, rect, self.render.effects_enabled);

            surface.rect = new;

            if grab.resize && !self.render.effects_enabled && old_buffer == surface.buffer_rect() {
                // Buffer and backdrop stay fixed in the shared content area.
                self.dirty
                    .outside(rect, old_content.clip(surface.content()));
            } else {
                self.dirty.add(rect);
            }

            if grab.resize {
                self.arrange()
            } else {
                // Dragged onto another output: the window takes its scale now;
                // the configure in its new logical units goes out on drop.
                if self.outputs.len() > 1 {
                    self.assign_dragged_surface_scales(grab.id);
                }

                self.position_children();
                self.position_popups();
                self.sync_surface_outputs(crate::output::outputs::output_id);
            }
        }

        self.refresh_tile_preview();

        true
    }
}
