use super::{dnd_grab::Grab, dnd_offer::DragOffer, toplevel_drag::Extension};
use crate::handlers::*;
use std::sync::Mutex;
use wayland_protocols::wp::cursor_shape::v1::server::wp_cursor_shape_device_v1::Shape;
use wl_data_device::WlDataDevice;
use wl_data_device_manager::DndAction;
use wl_data_offer::WlDataOffer;
use wl_data_source::WlDataSource;
use wl_surface::WlSurface;

#[derive(Default)]
pub(super) struct Source {
    pub(super) mimes: Vec<String>,
    pub(super) actions: Option<DndAction>,
    pub(super) used: bool,
    pub(super) extension: Extension,
}

pub(super) fn source(object: &WlDataSource) -> &Mutex<Source> {
    object.data().expect("data source state")
}

struct Target {
    device: WlDataDevice,
    surface: WlSurface,
    offer: Option<WlDataOffer>,
}

pub(crate) struct DragDrop {
    pub(super) source: Option<WlDataSource>,
    pub(super) origin: WlSurface,
    pub(super) grab: Grab,
    pub(super) icon: Option<WlSurface>,
    moving: Option<u32>,
    target: Option<Target>,
}

impl State {
    pub(crate) fn update_dnd_modifiers(&mut self) {
        if let Some(offer) = self
            .drag_drop
            .as_ref()
            .and_then(|drag| drag.target.as_ref())
            .and_then(|target| target.offer.as_ref())
        {
            DragOffer::modifiers(offer, self.seat.mods[0]);
        }

        self.update_dnd_cursor();
    }

    pub(super) fn update_dnd_cursor(&mut self) {
        let Some(drag) = self.drag_drop.as_ref() else {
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
            .map(DragOffer::action);

        let shape = match action {
            Some(DndAction::Copy) => Shape::Copy,
            Some(DndAction::Move) => Shape::Move,
            Some(DndAction::Ask) => Shape::DndAsk,
            _ => Shape::NoDrop,
        };

        self.set_cursor_shape(shape as u32);
    }

    pub(super) fn start_dnd(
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

        if self.drag.is_some() || self.drag_drop.is_some() || self.session_lock.locked() {
            return;
        }

        let is_cursor = self
            .cursor
            .source
            .as_ref()
            .and_then(|source| source.surface.as_ref())
            .is_some_and(|cursor| icon.as_ref() == Some(cursor));

        if let Some(object) = &icon
            && (is_cursor
                || self.surface_mut(object).is_some_and(|surface| {
                    !surface.drag_icon && (surface.has_role() || surface.xdg.is_some())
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
            surface.drag_icon = true;
            surface.stack = 3;
            if let Some((x, y)) = surface.pending_drag_offset.take() {
                surface.drag_offset.0 = surface.drag_offset.0.saturating_add(x);
                surface.drag_offset.1 = surface.drag_offset.1.saturating_add(y);
            }
            if !surface.mapped
                && let Some(cached) = surface.cursor_pixels.take()
            {
                let mut pixels = crate::state::PixelStorage::new(cached.image.pixels.len() * 4);
                for (dst, &px) in pixels
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(&cached.image.pixels)
                {
                    *dst = px.to_le_bytes();
                }
                surface.pixels = pixels;
                surface.image_w = cached.image.width as i32;
                surface.image_h = cached.image.height as i32;
                surface.alpha = true;
                surface.has_committed_buffer = true;
                surface.mapped = true;
                surface.refresh_geometry();
            }
        }

        if matches!(grab, Grab::Touch { .. }) {
            self.cancel_touches();
        } else {
            self.pointer_leave();
        }

        self.take_drag_press();
        self.drag_drop = Some(DragDrop {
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

    pub(crate) fn update_dnd(&mut self, time: u32) -> bool {
        let Some(mut drag) = self.drag_drop.take() else {
            return false;
        };

        if !drag.origin.is_alive()
            || self.session_lock.locked()
            || drag.source.as_ref().is_some_and(|s| !s.is_alive())
        {
            self.drag_drop = Some(drag);
            self.finish_drag(false);
            return true;
        }

        let point = drag.grab.point(self.hover.position);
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
            } else if let Some(device) = self.clipboard.drag_device(&surface) {
                let offer = drag
                    .source
                    .as_ref()
                    .and_then(|source| DragOffer::create(device, source));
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

        self.drag_drop = Some(drag);

        if target_changed {
            self.update_dnd_cursor();
        }

        true
    }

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

    pub(crate) fn cleanup_dnd(&mut self) {
        let dead = self.drag_drop.as_ref().is_some_and(|drag| {
            !drag.origin.is_alive() || drag.source.as_ref().is_some_and(|s| !s.is_alive())
        });
        if dead {
            self.finish_drag(false);
        }
    }

    pub(super) fn end_dnd(&mut self, mut drag: DragDrop, drop: bool) {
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
                        .map_or(drag.source.is_none(), DragOffer::drop)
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
                self.drop_on_output(id);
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

fn leave(target: Target) {
    if let Some(offer) = target.offer {
        DragOffer::leave(&offer);
    }

    if target.device.is_alive() {
        target.device.leave();
    }
}
