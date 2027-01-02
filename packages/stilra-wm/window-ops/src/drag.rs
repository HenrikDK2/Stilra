use crate::arrange::ArrangeState as _;
use crate::drag::float::DragFloatState as _;
use wayland_protocols::wp::cursor_shape::v1::server::wp_cursor_shape_device_v1::Shape;
use wm_anim::preview::AnimationPreviewState as _;
use wm_capture_ops::surface_scale::SurfaceScaleState as _;
use wm_commit_intake::configure::ArrangeConfigureSurface as _;
use wm_core_api::floating::Grab;
use wm_focus::place::PlaceState as _;
use wm_focus::popup_place::PopupPlaceState as _;
use wm_input_base::drag::preview::DragPreviewState as _;
use wm_input_base::input::pointer::grab::PointerGrabState as _;
use wm_links::contracts::SeatCursorShapeState as _;
use wm_links::contracts::SeatPointerGesturesState as _;
use wm_ops_base::profile::surfaces::ProfileSurfacesState as _;
use wm_state::{State, Surface};
use wm_window::outputs::output_at;
use wm_window::surface_outputs::SurfaceOutputsState as _;

pub mod float;

pub mod tile;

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
        let geometry = Grab::new(
            (x, y),
            old,
            self.model
                .rect(id)
                .expect("the dragged window was arranged"),
        );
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
                || wm_output::scale::border::width(self.focused_output_scale()),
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
            let monitor = wm_output::outputs::index_at(&self.outputs, point);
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
            // The find above takes only shown surfaces, and the window was just placed.
            let old = surface.rect.expect("a dragged surface is shown");
            let rect = new.expect("a carried window is placed");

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
                self.sync_surface_outputs(wm_dispatch_base::output_globals::output_id);
            }
        }

        self.refresh_tile_preview();

        true
    }
}
