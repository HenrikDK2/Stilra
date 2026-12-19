use crate::handlers::{State, wl_surface::WlSurface};
use wayland_server::Resource;
use wm_core::layout::Rect;

#[derive(Clone, Copy)]
pub(crate) enum Grab {
    Pointer(u32),
    Keyboard(u32),
    Touch {
        device: usize,
        slot: u32,
        point: (f64, f64),
    },
}

impl Grab {
    pub(super) fn point(self, pointer: (f64, f64)) -> (f64, f64) {
        match self {
            Self::Touch { point, .. } => point,
            _ => pointer,
        }
    }

    pub(super) fn code(self) -> u32 {
        match self {
            Self::Pointer(button) => button,
            Self::Keyboard(key) => key,
            Self::Touch { slot, .. } => slot,
        }
    }

    fn is_contact(self, device: usize, slot: Option<u32>) -> bool {
        matches!(self, Self::Touch { device: owner, slot: contact, .. }
            if owner == device && slot.is_none_or(|slot| slot == contact))
    }
}

pub(crate) struct Press {
    surface: WlSurface,
    serial: u32,
    grab: Grab,
    held: bool,
    used_for_drag: bool,
}

impl Press {
    pub(crate) fn new(surface: WlSurface, serial: u32, grab: Grab) -> Self {
        Self {
            surface,
            serial,
            grab,
            held: true,
            used_for_drag: false,
        }
    }
}

impl State {
    /// Seat reset and session lock cancel interactions before synthesizing their final releases.
    pub(crate) fn cancel_input_drag(&mut self) {
        if self.drag_drop.is_some() {
            self.finish_drag(false);
        }
        if let Some(drag) = self.drag {
            self.cancel_window_drag(drag.id);
        }
        self.seat.handlers.grab_press = None;
    }

    pub(crate) fn cancel_touch_drag(&mut self) {
        if self
            .drag_drop
            .as_ref()
            .is_some_and(|drag| matches!(drag.grab, Grab::Touch { .. }))
        {
            self.finish_drag(false);
        }
    }

    pub(crate) fn record_key_grab(&mut self, key: u32, delivered: bool, serial: u32) {
        if self
            .seat
            .handlers
            .grab_press
            .as_ref()
            .is_some_and(|press| press.held && !matches!(press.grab, Grab::Keyboard(_)))
        {
            return;
        }

        if delivered && let Some(surface) = self.focused.clone() {
            self.seat.handlers.grab_press = Some(Press::new(surface, serial, Grab::Keyboard(key)));
        }
    }

    pub(crate) fn record_grab(&mut self, surface: WlSurface, grab: Grab) {
        self.seat.handlers.grab_press = Some(Press::new(surface, self.serial, grab));
    }

    pub(super) fn drag_grab(&self, origin: &WlSurface, serial: u32) -> Option<Grab> {
        let press = self.seat.handlers.grab_press.as_ref()?;

        if &press.surface != origin || press.serial != serial || !press.held || press.used_for_drag
        {
            return None;
        }

        let held = match press.grab {
            // The press remains valid when a motion crosses the origin's edge
            // before the client's start_drag request reaches the compositor.
            Grab::Pointer(_) => true,
            Grab::Keyboard(key) => {
                self.focused.as_ref() == Some(origin)
                    && self
                        .seat
                        .keyboards
                        .iter()
                        .any(|keyboard| keyboard.holds(key, origin))
            }
            Grab::Touch { .. } => true,
        };

        held.then_some(press.grab)
    }

    pub(super) fn take_drag_press(&mut self) {
        if let Some(press) = &mut self.seat.handlers.grab_press {
            press.used_for_drag = true;
        }
    }

    pub(in crate::handlers) fn popup_grab_allowed(&self, popup: &WlSurface, serial: u32) -> bool {
        !self.session_lock.locked()
            && self.seat.handlers.grab_press.as_ref().is_some_and(|press| {
                press.serial == serial
                    && !press.used_for_drag
                    && press.surface.is_alive()
                    && press.surface.id().same_client_as(&popup.id())
            })
    }

    pub(crate) fn update_pointer_dnd(&mut self, time: u32) -> bool {
        if self.session_lock.locked() {
            if self.drag_drop.is_some() {
                self.finish_drag(false);
            }
            return false;
        }

        if self
            .drag_drop
            .as_ref()
            .is_some_and(|drag| matches!(drag.grab, Grab::Touch { .. }))
        {
            return false;
        }

        self.update_dnd(time)
    }

    pub(crate) fn dnd_button(&mut self, button: u32, down: bool) -> bool {
        let grabbed = |grab| matches!(grab, Grab::Pointer(pressed) if pressed == button);

        let mut consumed_release = false;

        if !down
            && let Some(press) = &mut self.seat.handlers.grab_press
            && press.held
            && grabbed(press.grab)
        {
            press.held = false;
            consumed_release = press.used_for_drag;
        }

        let Some(drag) = &self.drag_drop else {
            return consumed_release;
        };

        if !down && grabbed(drag.grab) {
            self.finish_drag(!self.session_lock.locked());
        }

        !self
            .drag_drop
            .as_ref()
            .is_some_and(|drag| matches!(drag.grab, Grab::Touch { .. }))
    }

    pub(crate) fn dnd_key(&mut self, key: u32, down: bool) -> bool {
        if !down
            && let Some(press) = &mut self.seat.handlers.grab_press
            && matches!(press.grab, Grab::Keyboard(held) if held == key)
            && !self
                .seat
                .keyboards
                .iter()
                .any(|keyboard| keyboard.holds(key, &press.surface))
        {
            press.held = false;
        }
        if let Some(drag) = &self.drag_drop {
            if down && key == 1 {
                self.finish_drag(false);
                return true;
            }

            if !down
                && matches!(drag.grab, Grab::Keyboard(pressed) if pressed == key)
                && !self
                    .seat
                    .keyboards
                    .iter()
                    .any(|keyboard| keyboard.holds(key, &drag.origin))
            {
                self.finish_drag(!self.session_lock.locked());
            }
        }

        false
    }

    pub(crate) fn dnd_touch_motion(
        &mut self,
        device: usize,
        slot: u32,
        time: u32,
        point: (f64, f64),
    ) -> bool {
        let touch = Grab::Touch {
            device,
            slot,
            point,
        };

        if let Some(press) = &mut self.seat.handlers.grab_press
            && press.grab.is_contact(device, Some(slot))
        {
            press.grab = touch;
        }

        if let Some(drag) = &mut self.drag_drop
            && drag.grab.is_contact(device, Some(slot))
        {
            drag.grab = touch;
            return self.update_dnd(time);
        }

        false
    }

    pub(crate) fn dnd_touch_end(&mut self, device: usize, slot: Option<u32>) -> bool {
        if let Some(press) = &mut self.seat.handlers.grab_press
            && press.grab.is_contact(device, slot)
        {
            if slot.is_some() {
                press.held = false;
            } else {
                self.seat.handlers.grab_press = None;
            }
        }

        if self
            .drag_drop
            .as_ref()
            .is_some_and(|drag| drag.grab.is_contact(device, slot))
        {
            self.finish_drag(slot.is_some() && !self.session_lock.locked());
            return true;
        }

        false
    }

    pub(super) fn finish_drag(&mut self, dropped: bool) {
        let drag = self.drag_drop.take().unwrap();
        let pointer = !matches!(drag.grab, Grab::Touch { .. });

        if matches!(drag.grab, Grab::Pointer(_)) {
            self.seat.pressed_button = None;
        }

        self.end_dnd(drag, dropped);

        if pointer && !self.session_lock.locked() {
            self.repoint(0, self.hover.position.0, self.hover.position.1);
        }
    }

    pub(super) fn position_drag_icon(
        &mut self,
        icon: Option<&WlSurface>,
        point: Option<(f64, f64)>,
    ) {
        let locked = self.session_lock.locked();
        let Some(surface) = icon.and_then(|icon| self.surface_mut(icon)) else {
            return;
        };

        let rect = point
            .filter(|_| !locked && surface.mapped && surface.obj.is_alive())
            .map(|(x, y)| {
                let (dx, dy) = surface.drag_offset;

                Rect::new(
                    (x as i32).saturating_add(surface.scale.to_physical(dx)),
                    (y as i32).saturating_add(surface.scale.to_physical(dy)),
                    surface.image_w,
                    surface.image_h,
                )
            });

        if surface.rect != rect {
            let old = std::mem::replace(&mut surface.rect, rect);

            for area in old.into_iter().chain(rect) {
                self.dirty.add(area);
            }

            self.position_children();
        }
    }

    pub(crate) fn commit_drag_icon(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];
        if !surface.drag_icon {
            if surface.has_role() {
                surface.pending_drag_offset = None;
            }
            return;
        }

        let offset = surface.pending_drag_offset.take();

        if let Some((x, y)) = offset {
            surface.drag_offset.0 = surface.drag_offset.0.saturating_add(x);
            surface.drag_offset.1 = surface.drag_offset.1.saturating_add(y);
        }

        if self.session_lock.locked() {
            let icon = self.surfaces[index].obj.clone();
            self.position_drag_icon(Some(&icon), None);
            return;
        }

        if let Some(drag) = &self.drag_drop {
            let point = drag.grab.point(self.hover.position);
            let icon = drag.icon.clone();
            self.position_drag_icon(icon.as_ref(), Some(point));
        }
    }
}
