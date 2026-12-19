use crate::state::{State, Surface};
use crate::trace::Event;
use wayland_protocols::wp::cursor_shape::v1::server::wp_cursor_shape_device_v1::Shape;
use wm_core::floating::Grab;
use wm_core::layout::Rect;

mod tile;

#[derive(Clone, Copy)]
pub struct Drag {
    pub id: u32,
    button: u32,
    consumed: bool,
    pub(crate) resize: bool,
    pub geometry: Grab,
    pub edge: crate::xwayland::interactive::FixedAxis,
    placement: tile::Placement,
}

impl State {
    pub(crate) fn cancel_unmapped_window_drag(&mut self) {
        if let Some(drag) = self.drag
            && !self
                .surfaces
                .iter()
                .any(|surface| surface.id == drag.id && surface.mapped)
        {
            self.cancel_window_drag(drag.id);
        }
    }

    pub(crate) fn cancel_window_drag(&mut self, id: u32) {
        if self.drag.is_some_and(|drag| drag.id == id) {
            let drag = self.take_drag().expect("active window drag");
            self.show_tile_preview(None);

            if drag.consumed {
                self.set_cursor_shape(Shape::Default as u32);
            }
        }
    }

    pub(crate) fn holding_window_move(&self) -> bool {
        self.drag_drop.is_none()
            && self
                .drag
                .is_some_and(|drag| !drag.resize && drag.button == 272)
    }

    /// Keeps the existing move grab and its global pointer-to-window offset.
    pub(crate) fn switch_workspace(&mut self, target: usize) {
        if self.holding_window_move()
            && let Some(drag) = self.drag
            && self
                .model
                .switch_with_move(target, self.output_at(self.hover.position), drag.id)
        {
            return;
        }

        self.model.switch(target);
    }

    pub fn update_stack_roots(&mut self) {
        let mut floating = std::mem::take(&mut self.arrange_scratch.floating);
        floating.clear();
        floating.extend(self.model.stack());
        if floating.is_empty() {
            for s in &mut self.surfaces {
                s.stack_root = None;
            }
        } else if self.surfaces.iter().any(crate::state::Surface::is_child) {
            let mut index = std::mem::take(&mut self.arrange_scratch.parents);
            index.rebuild(&self.surfaces);
            for i in 0..self.surfaces.len() {
                let root = self.surfaces[index.root(&self.surfaces, i)].id;
                self.surfaces[i].stack_root = floating.contains(&root).then_some(root);
            }
            self.arrange_scratch.parents = index;
        } else {
            for s in &mut self.surfaces {
                s.stack_root = floating.contains(&s.id).then_some(s.id);
            }
        }
        self.arrange_scratch.floating = floating;
        // Stacking changed: a peek whose window left the screen or rose ends.
        self.peek_validate();
    }

    pub fn set_floating(&mut self, id: u32, on: bool, center: Option<(i32, i32)>) {
        self.set_floating_at(id, on, center, None);
    }

    fn set_floating_at(
        &mut self,
        id: u32,
        on: bool,
        center: Option<(i32, i32)>,
        move_origin: Option<Rect>,
    ) {
        let Some(s) = self.surfaces.iter_mut().find(|s| s.id == id) else {
            return;
        };

        let area = self.model.usable_area();
        let (cx, cy) = center
            .or_else(|| {
                s.parent_id
                    .and_then(|id| self.model.rect(id))
                    .map(|r| (r.x + r.w / 2, r.y + r.h / 2))
            })
            .unwrap_or((area.x + area.w / 2, area.y + area.h / 2));
        let r = s.limits.centered(
            (cx, cy),
            (s.geometry_rect().w, s.geometry_rect().h),
            s.border_width(),
        );
        let first = on && !s.ever_floated && s.top.is_some();

        if self.model.set_float(id, on, r) {
            s.prefer_size = first && move_origin.is_none();
            s.configured = None;
            s.anchor_buffer = (false, false);
            s.ever_floated |= on;
            s.resize_serial = None;

            if let Some(rect) = move_origin.or_else(|| self.model.rect(id)) {
                self.model.place(id, rect);
            }

            self.trace.push(Event::Float(id, on));
            self.arrange();
        }
    }

    pub fn start_interactive(&mut self, id: u32, button: u32, resize: bool, consumed: bool) {
        if self.session_lock.locked() {
            return;
        }

        let Some(old) = self.model.rect(id) else {
            return;
        };

        let (x, y) = (self.hover.position.0 as i32, self.hover.position.1 as i32);
        let move_origin = (!resize && button == 272)
            .then(|| self.model.placed_tile(id))
            .flatten();

        if move_origin.is_some() {
            self.model.focus(id);
        }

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
        let placement = tile::Placement::new(self.tile_key_held());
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

    pub(crate) fn start_attached_move(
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

    pub fn drag_button(&mut self, button: u32, down: bool) -> bool {
        let mask = match button {
            272 => 1,
            273 => 2,
            _ => 0,
        };

        if !down {
            let consumed = self.consumed_buttons & mask != 0;
            self.consumed_buttons &= !mask;

            self.seat.pressed_button.take_if(|(_, b, _)| *b == button);

            if self.drag.is_some_and(|d| d.button == button) {
                self.refresh_tile_preview();
                let d = self.take_drag().unwrap();
                self.show_tile_preview(None);

                if !d.resize && !self.finish_tile_drop(d) {
                    self.drop_on_output(d.id);
                }

                if d.consumed {
                    self.set_cursor_shape(Shape::Default as u32);
                    self.repoint(0, self.hover.position.0, self.hover.position.1);
                }

                return d.consumed;
            }

            return consumed;
        }

        let Some(s) = self.surfaces.iter().find(|s| {
            Some(&s.obj) == self.hover.over.as_ref()
                && (s.top.is_some() || s.x.window.is_some() && !s.x.floating)
        }) else {
            return false;
        };
        let id = s.id;

        if self.seat.mods[0] == self.seat.binding_mod && matches!(button, 272 | 273) {
            self.consumed_buttons |= mask;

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

    pub fn drag_motion(&mut self, x: i32, y: i32) -> bool {
        let Some(grab) = self.drag else { return false };
        if self.session_lock.locked() {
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
            surface.limits,
            surface.border_width(),
        );
        let old_buffer = surface.buffer_rect();
        let old_content = surface.content();

        if grab.resize {
            surface.anchor_buffer = (grab.geometry.left, grab.geometry.top);
            surface.prefer_size = false;
        }

        let before = self.model.rect(grab.id);
        self.model.place(grab.id, placed);
        let wanted = self.model.rect(grab.id);
        let new = wanted.map(|placed| surface.tile(placed, true, surface.border));

        if surface.rect == new {
            if grab.resize
                && let Some(wanted) = wanted.filter(|_| wanted != before)
            {
                // A wanted size change can leave the committed tile untouched.
                // On one output only the toplevel configure then needs updating.
                if self.outputs.len() == 1 && surface.top.is_some() && surface.border {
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
                self.sync_surface_outputs();
            }
        }

        self.refresh_tile_preview();

        true
    }
}
