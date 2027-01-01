use crate::commit::cursor_surface::CursorSurfaceSurfaceOps as _;
use crate::commit::drag_icon::DragIconState as _;
use crate::drag::DragState as _;
use crate::drag::float::drop_on_output;
use crate::handlers::selection::dnd_grab::DndGrabState as _;
use crate::handlers::*;
use crate::input::input_devices::touch::TouchState as _;
use crate::input::pointer::PointerEventState as _;
use crate::input::pointer::grab::PointerGrabState as _;
use crate::profile::surfaces::ProfileSurfacesState as _;
use crate::state::Surface;
use crate::state::contracts::SeatCursorShapeState as _;
use std::sync::Mutex;
use wayland_protocols::wp::cursor_shape::v1::server::wp_cursor_shape_device_v1::Shape;
use wl_data_device::WlDataDevice;
use wl_data_device_manager::DndAction;
use wl_data_offer::WlDataOffer;
use wl_data_source::WlDataSource;
use wl_surface::WlSurface;
use wm_seat_model::grab::Grab;
use wm_shell_model::selection::{DragDrop, Source, Target};

unbound!(std::sync::Mutex<Source>);

pub(super) fn source(object: &WlDataSource) -> &Mutex<Source> {
    object
        .data::<Data<Mutex<Source>>>()
        .expect("data source state")
}

pub(crate) trait DndState {
    fn update_dnd_modifiers(&mut self);

    fn update_dnd_cursor(&mut self);

    fn start_dnd(
        &mut self,
        device: &WlDataDevice,
        origin: WlSurface,
        offered: Option<WlDataSource>,
        icon: Option<WlSurface>,
        serial: u32,
    );

    fn update_dnd(&mut self, time: u32) -> bool;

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

        self.update_dnd_cursor();
    }

    fn update_dnd_cursor(&mut self) {
        let Some(drag) = self.selection.drag_drop.as_ref() else {
            return;
        };

        if !matches!(drag.grab, Grab::Pointer(_)) || drag.source.is_none() || drag.moving.is_some()
        {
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

        self.set_cursor_shape(shape as u32);
    }

    fn start_dnd(
        &mut self,
        device: &WlDataDevice,
        origin: WlSurface,
        offered: Option<WlDataSource>,
        icon: Option<WlSurface>,
        serial: u32,
    ) {
        let Some(grab) = self.drag_grab(&origin, serial) else {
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
            let mut source = source(object).lock().unwrap();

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
            self.cancel_touches();
        } else {
            self.pointer_leave();
        }

        self.take_drag_press();
        self.selection.drag_drop = Some(DragDrop {
            source: offered,
            origin,
            grab,
            icon,
            moving: None,
            target: None,
        });
        self.update_dnd(0);
        self.update_dnd_cursor();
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

        if drag.target.as_ref().is_some_and(|target| {
            !target.device.is_alive()
                || hit
                    .as_ref()
                    .is_none_or(|(surface, ..)| *surface != target.surface)
        }) {
            target_changed = true;
            leave(drag.target.take().unwrap());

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
            self.update_dnd_cursor();
        }

        true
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
            source(&object).lock().unwrap().extension.ended = true;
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

trait DndStateLocal {
    fn move_dnd_toplevel(&mut self, drag: &mut DragDrop, pos: (f64, f64));
}

impl DndStateLocal for State {
    fn move_dnd_toplevel(&mut self, drag: &mut DragDrop, (x, y): (f64, f64)) {
        let attached = drag
            .source
            .as_ref()
            .and_then(|object| source(object).lock().unwrap().extension.attached.clone());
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
