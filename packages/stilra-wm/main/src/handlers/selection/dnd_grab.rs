use crate::input::pointer::grab::PointerGrabState as _;
use crate::{
    drag::DragState as _,
    handlers::{State, selection::dnd::DndState as _, wl_surface::WlSurface},
};
use wayland_server::Resource;

pub(crate) use wm_seat_model::{drag_press::Press, grab::Grab};

pub(crate) trait DndGrabState {
    /// Seat reset and session lock cancel interactions before synthesizing their final releases.
    fn cancel_input_drag(&mut self);

    fn cancel_touch_drag(&mut self);

    fn record_key_grab(&mut self, key: u32, delivered: bool, serial: u32);

    fn record_grab(&mut self, surface: WlSurface, grab: Grab);

    fn drag_grab(&self, origin: &WlSurface, serial: u32) -> Option<Grab>;

    fn take_drag_press(&mut self);

    fn popup_grab_allowed(&self, popup: &WlSurface, serial: u32) -> bool;

    fn update_pointer_dnd(&mut self, time: u32) -> bool;

    fn dnd_button(&mut self, button: u32, down: bool) -> bool;

    fn dnd_key(&mut self, key: u32, down: bool) -> bool;

    fn dnd_touch_motion(&mut self, device: usize, slot: u32, time: u32, point: (f64, f64)) -> bool;

    fn dnd_touch_end(&mut self, device: usize, slot: Option<u32>) -> bool;

    fn finish_drag(&mut self, dropped: bool);
}

impl DndGrabState for State {
    fn cancel_input_drag(&mut self) {
        if self.selection.drag_drop.is_some() {
            self.finish_drag(false);
        }
        if let Some(drag) = self.drag {
            self.cancel_window_drag(drag.id);
        }
        self.seat.handlers.grab_press = None;
    }

    fn cancel_touch_drag(&mut self) {
        if self
            .selection
            .drag_drop
            .as_ref()
            .is_some_and(|drag| matches!(drag.grab, Grab::Touch { .. }))
        {
            self.finish_drag(false);
        }
    }

    fn record_key_grab(&mut self, key: u32, delivered: bool, serial: u32) {
        if self
            .seat
            .handlers
            .grab_press
            .as_ref()
            .is_some_and(|press| press.held() && !matches!(press.grab(), Grab::Keyboard(_)))
        {
            return;
        }

        if delivered && let Some(surface) = self.focused.clone() {
            self.seat.handlers.grab_press = Some(Press::new(surface, serial, Grab::Keyboard(key)));
        }
    }

    fn record_grab(&mut self, surface: WlSurface, grab: Grab) {
        self.seat.handlers.grab_press = Some(Press::new(surface, self.serial, grab));
    }

    fn drag_grab(&self, origin: &WlSurface, serial: u32) -> Option<Grab> {
        let press = self.seat.handlers.grab_press.as_ref()?;

        if press.surface() != origin
            || press.serial() != serial
            || !press.held()
            || press.used_for_drag()
        {
            return None;
        }

        let held = match press.grab() {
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

        held.then_some(press.grab())
    }

    fn take_drag_press(&mut self) {
        if let Some(press) = &mut self.seat.handlers.grab_press {
            press.use_for_drag();
        }
    }

    fn popup_grab_allowed(&self, popup: &WlSurface, serial: u32) -> bool {
        !self.session.lock.locked()
            && self.seat.handlers.grab_press.as_ref().is_some_and(|press| {
                press.serial() == serial
                    && !press.used_for_drag()
                    && press.surface().is_alive()
                    && press.surface().id().same_client_as(&popup.id())
            })
    }

    fn update_pointer_dnd(&mut self, time: u32) -> bool {
        if self.session.lock.locked() {
            if self.selection.drag_drop.is_some() {
                self.finish_drag(false);
            }
            return false;
        }

        if self
            .selection
            .drag_drop
            .as_ref()
            .is_some_and(|drag| matches!(drag.grab, Grab::Touch { .. }))
        {
            return false;
        }

        self.update_dnd(time)
    }

    fn dnd_button(&mut self, button: u32, down: bool) -> bool {
        let grabbed = |grab| matches!(grab, Grab::Pointer(pressed) if pressed == button);

        let mut consumed_release = false;

        if !down
            && let Some(press) = &mut self.seat.handlers.grab_press
            && press.held()
            && grabbed(press.grab())
        {
            press.release();
            consumed_release = press.used_for_drag();
        }

        let Some(drag) = &self.selection.drag_drop else {
            return consumed_release;
        };

        if !down && grabbed(drag.grab) {
            self.finish_drag(!self.session.lock.locked());
        }

        !self
            .selection
            .drag_drop
            .as_ref()
            .is_some_and(|drag| matches!(drag.grab, Grab::Touch { .. }))
    }

    fn dnd_key(&mut self, key: u32, down: bool) -> bool {
        if !down
            && let Some(press) = &mut self.seat.handlers.grab_press
            && matches!(press.grab(), Grab::Keyboard(held) if held == key)
            && !self
                .seat
                .keyboards
                .iter()
                .any(|keyboard| keyboard.holds(key, press.surface()))
        {
            press.release();
        }
        if let Some(drag) = &self.selection.drag_drop {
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
                self.finish_drag(!self.session.lock.locked());
            }
        }

        false
    }

    fn dnd_touch_motion(&mut self, device: usize, slot: u32, time: u32, point: (f64, f64)) -> bool {
        let touch = Grab::Touch {
            device,
            slot,
            point,
        };

        if let Some(press) = &mut self.seat.handlers.grab_press
            && press.grab().is_contact(device, Some(slot))
        {
            press.retarget(touch);
        }

        if let Some(drag) = &mut self.selection.drag_drop
            && drag.grab.is_contact(device, Some(slot))
        {
            drag.grab = touch;
            return self.update_dnd(time);
        }

        false
    }

    fn dnd_touch_end(&mut self, device: usize, slot: Option<u32>) -> bool {
        if let Some(press) = &mut self.seat.handlers.grab_press
            && press.grab().is_contact(device, slot)
        {
            if slot.is_some() {
                press.release();
            } else {
                self.seat.handlers.grab_press = None;
            }
        }

        if self
            .selection
            .drag_drop
            .as_ref()
            .is_some_and(|drag| drag.grab.is_contact(device, slot))
        {
            self.finish_drag(slot.is_some() && !self.session.lock.locked());
            return true;
        }

        false
    }

    fn finish_drag(&mut self, dropped: bool) {
        let drag = self.selection.drag_drop.take().unwrap();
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
}
