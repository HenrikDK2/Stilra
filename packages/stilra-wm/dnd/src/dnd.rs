use crate::prelude::*;
use wayland_protocols::wp::cursor_shape::v1::server::wp_cursor_shape_device_v1::Shape;
use wl_data_device::WlDataDevice;
use wl_data_source::WlDataSource;
use wl_surface::WlSurface;
use wm_commit_intake::cursor_surface::CursorSurfaceSurfaceOps as _;
use wm_focus::drag_icon::DragIconState as _;
use wm_input_base::input::pointer::PointerEventState as _;
use wm_input_base::input::pointer::grab::PointerGrabState as _;
use wm_links::contracts::SeatCursorShapeState as _;
use wm_ops_base::profile::surfaces::ProfileSurfacesState as _;
use wm_seat_model::grab::Grab;
use wm_selection::clipboard::source;
use wm_selection::dnd_contract::{
    AttachedSurface, DragOfferDevice, DragOfferOps, update_dnd_cursor,
};
use wm_shell_model::selection::{DragDrop, Target};
use wm_window_ops::drag::DragState as _;
use wm_window_ops::drag::float::drop_on_output;

pub trait DndState {
    fn update_dnd_modifiers(&mut self);

    fn start_dnd(
        &mut self,
        device: &WlDataDevice,
        origin: WlSurface,
        offered: Option<WlDataSource>,
        icon: Option<WlSurface>,
        serial: u32,
    );

    fn update_dnd(&mut self, time: u32) -> bool;

    fn finish_drag(&mut self, dropped: bool);

    fn cleanup_dnd(&mut self);

    fn end_dnd(&mut self, drag: DragDrop, drop: bool);
}

impl DndState for State {
    fn update_dnd_modifiers(&mut self) {
        if let Some(offer) = self
            .selection
            .drag_drop
            .as_ref()
            .and_then(|drag| drag.target.as_ref())
            .and_then(|target| target.offer.as_ref())
        {
            offer.drag_modifiers(self.seat.mods[0]);
        }

        update_dnd_cursor(self);
    }

    fn start_dnd(
        &mut self,
        device: &WlDataDevice,
        origin: WlSurface,
        offered: Option<WlDataSource>,
        icon: Option<WlSurface>,
        serial: u32,
    ) {
        let press = self.seat.handlers.grab_press.as_ref();
        let (focused, keyboards) = (self.focused.as_ref(), &self.seat.keyboards);
        let Some(grab) =
            press.and_then(|press| press.drag_grab(&origin, serial, focused, keyboards))
        else {
            return;
        };

        if self.drag.is_some() || self.selection.drag_drop.is_some() || self.session.lock.locked() {
            return;
        }

        let is_cursor = self
            .pointer
            .cursor
            .source
            .as_ref()
            .and_then(|source| source.surface.as_ref())
            .is_some_and(|cursor| icon.as_ref() == Some(cursor));

        if let Some(object) = &icon
            && (is_cursor
                || self.surface_mut(object).is_some_and(|surface| {
                    !surface.drag.role && (surface.has_role() || surface.xdg.is_some())
                }))
        {
            device.post_error(wl_data_device::Error::Role, "drag icon already has a role");
            return;
        }

        if let Some(object) = &offered {
            let mut source = source(object)
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);

            if source.used {
                device.post_error(
                    wl_data_device::Error::UsedSource,
                    "data source already used",
                );
                return;
            }

            source.used = true;
        }

        if let Some(surface) = icon.as_ref().and_then(|object| self.surface_mut(object)) {
            surface.drag.role = true;
            surface.order.layer = 3;
            if let Some((x, y)) = surface.drag.pending_offset.take() {
                surface.drag.offset.0 = surface.drag.offset.0.saturating_add(x);
                surface.drag.offset.1 = surface.drag.offset.1.saturating_add(y);
            }
            if !surface.mapped {
                surface.inherit_roleless_pixels();
                surface.image.committed |= surface.mapped;
            }
        }

        if matches!(grab, Grab::Touch { .. }) {
            wm_input::touch::cancel_all(&mut self.seat.touches);
        } else {
            self.pointer_leave();
        }

        if let Some(press) = &mut self.seat.handlers.grab_press {
            press.use_for_drag();
        }
        self.selection.drag_drop = Some(DragDrop {
            source: offered,
            origin,
            grab,
            icon,
            moving: None,
            target: None,
        });
        self.update_dnd(0);
        update_dnd_cursor(self);
    }

    fn update_dnd(&mut self, time: u32) -> bool {
        let Some(mut drag) = self.selection.drag_drop.take() else {
            return false;
        };

        if !drag.origin.is_alive()
            || self.session.lock.locked()
            || drag.source.as_ref().is_some_and(|s| !s.is_alive())
        {
            self.selection.drag_drop = Some(drag);
            self.finish_drag(false);
            return true;
        }

        let point = drag.grab.point(self.pointer.hover.position);
        self.position_drag_icon(drag.icon.as_ref(), Some(point));
        self.move_dnd_toplevel(&mut drag, point);
        let hit = self.drag_hit(point, drag.moving).filter(|(surface, ..)| {
            drag.source.is_some() || drag.origin.id().same_client_as(&surface.id())
        });

        let mut target_changed = false;

        if let Some(target) = drag.target.take_if(|target| {
            !target.device.is_alive()
                || hit
                    .as_ref()
                    .is_none_or(|(surface, ..)| *surface != target.surface)
        }) {
            target_changed = true;
            leave(target);

            if let Some(source) = &drag.source {
                source.target(None);
            }
        }

        if let Some((surface, rect, scale)) = hit {
            let (x, y) = scale.local_point(point, (rect.x, rect.y));

            if let Some(target) = &drag.target {
                if time != 0 {
                    target.device.motion(time, x, y);
                }
            } else if let Some(device) = self.selection.clipboard.drag_device(&surface) {
                let offer = drag
                    .source
                    .as_ref()
                    .and_then(|source| device.create_drag_offer(source));
                self.serial = self.serial.wrapping_add(1);
                device.enter(self.serial, &surface, x, y, offer.as_ref());
                target_changed = true;
                drag.target = Some(Target {
                    device: device.clone(),
                    surface,
                    offer,
                });
            }
        }

        self.selection.drag_drop = Some(drag);

        if target_changed {
            update_dnd_cursor(self);
        }

        true
    }

    fn finish_drag(&mut self, dropped: bool) {
        let drag = self
            .selection
            .drag_drop
            .take()
            .expect("a finishing drag exists");
        let pointer = !matches!(drag.grab, Grab::Touch { .. });

        if matches!(drag.grab, Grab::Pointer(_)) {
            self.seat.pressed_button = None;
        }

        self.end_dnd(drag, dropped);

        // A repoint without the drag and drop that just ended.
        if pointer && !self.session.lock.locked() {
            let (x, y) = self.pointer.hover.position;
            if !self.drag_motion(x as i32, y as i32) {
                self.route_pointer(0, true, None);
            }
        }
    }

    fn cleanup_dnd(&mut self) {
        let dead = self.selection.drag_drop.as_ref().is_some_and(|drag| {
            !drag.origin.is_alive() || drag.source.as_ref().is_some_and(|s| !s.is_alive())
        });
        if dead {
            self.finish_drag(false);
        }
    }

    fn end_dnd(&mut self, mut drag: DragDrop, drop: bool) {
        self.position_drag_icon(drag.icon.as_ref(), None);

        if matches!(drag.grab, Grab::Pointer(_)) && drag.source.is_some() {
            self.set_cursor_shape(Shape::Default as u32);
        }

        let dropped = drop
            && drag.target.as_ref().is_some_and(|target| {
                target.device.is_alive()
                    && target
                        .offer
                        .as_ref()
                        .map_or(drag.source.is_none(), DragOfferOps::drag_drop)
            });

        if let Some(target) = drag.target.take() {
            if dropped {
                target.device.drop();
                target.device.leave();
            } else {
                leave(target);
            }
        }

        if let Some(id) = drag.moving {
            self.take_drag();

            if drop {
                drop_on_output(self, id);
            }
        }

        if let Some(object) = drag.source.filter(Resource::is_alive) {
            source(&object)
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .extension
                .ended = true;
            let detached = drop && drag.moving.is_some() && !dropped;

            if object.version() >= 3 && (dropped || detached) {
                object.dnd_drop_performed();

                if detached {
                    object.dnd_finished();
                }
            } else if !dropped && object.version() >= 3 {
                object.cancelled();
            }
        }
    }
}

trait DndStateLocal {
    fn move_dnd_toplevel(&mut self, drag: &mut DragDrop, pos: (f64, f64));
}

impl DndStateLocal for State {
    fn move_dnd_toplevel(&mut self, drag: &mut DragDrop, (x, y): (f64, f64)) {
        let attached = drag.source.as_ref().and_then(|object| {
            source(object)
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .extension
                .attached
                .clone()
        });
        let Some(attached) = attached else { return };
        let Some(surface) = attached.surface(self).filter(|surface| surface.mapped) else {
            if drag.moving.take().is_some() {
                self.take_drag();
            }

            return;
        };

        let id = surface.id;
        let position = (x as i32, y as i32);

        if drag.moving != Some(id) {
            let offset = (
                surface.scale.to_physical(attached.offset.0),
                surface.scale.to_physical(attached.offset.1),
            );
            self.start_attached_move(id, drag.grab.code(), position, offset);
            drag.moving = Some(id);
        }

        self.drag_motion(position.0, position.1);
    }
}

fn leave(target: Target) {
    if let Some(offer) = target.offer {
        offer.drag_leave();
    }

    if target.device.is_alive() {
        target.device.leave();
    }
}
