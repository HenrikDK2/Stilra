//! Wayland touch sequences. Each contact keeps its down surface until up.

use crate::{handlers::dnd_grab::Grab, state::State};
use stilra_input::Event;
use wayland_server::{
    Resource,
    protocol::{wl_surface::WlSurface, wl_touch::WlTouch},
};

struct Contact {
    device: usize,
    slot: u32,
    id: i32,
    surface: WlSurface,
}

pub(crate) struct Touch {
    object: WlTouch,
    contacts: Vec<Contact>,
    next_id: i32,
    pending: bool,
}

impl Touch {
    pub fn new(object: WlTouch) -> Self {
        Self {
            object,
            contacts: Vec::new(),
            next_id: 0,
            pending: false,
        }
    }

    fn cancel(&mut self) {
        if self.pending || !self.contacts.is_empty() {
            self.object.cancel();
            self.contacts.clear();
            self.pending = false;
        }
    }
}

impl State {
    pub(super) fn touch_event(&mut self, device: usize, time: u32, output: usize, event: Event) {
        let output = &self.outputs[output];
        let (width, height) = output.native_size();
        let point = |x: f64, y: f64| {
            output.native_to_canvas((x * f64::from(width - 1), y * f64::from(height - 1)))
        };

        match event {
            Event::AbsoluteMotion { x, y } => {
                let (x, y) = point(x, y);
                self.motion(time, x, y);
            }
            Event::TouchDown { slot, x, y } => self.touch_down(device, slot, time, point(x, y)),
            Event::TouchMotion { slot, x, y } => self.touch_motion(device, slot, time, point(x, y)),
            Event::TouchUp { slot } => self.touch_up(device, slot, time),
            Event::TouchCancel => self.cancel_touch_device(device),
            Event::TouchFrame => {
                for touch in &mut self.seat.touches {
                    if std::mem::take(&mut touch.pending) {
                        touch.object.frame();
                    }
                }
            }
            _ => {}
        }
    }

    fn touch_down(&mut self, device: usize, slot: u32, time: u32, point: (f64, f64)) {
        let target = self.input_target(point).map(|target| {
            let rect = target.buffer_rect();
            (
                target.focusable_window(),
                target.obj.clone(),
                target.scale.local_point(point, (rect.x, rect.y)),
            )
        });

        if self.focused.as_ref() != target.as_ref().map(|(_, surface, _)| surface)
            && self.dismiss_popup()
        {
            return;
        }

        let Some((window, surface, (x, y))) = target else {
            return;
        };

        if let Some(window) = window
            && self.model.current() != Some(window)
            && !self.focus_locked()
        {
            self.pointer_focus(window);
            self.arrange();
        }

        self.serial = self.serial.wrapping_add(1);

        if self
            .seat
            .touches
            .iter()
            .any(|touch| touch.object.id().same_client_as(&surface.id()))
        {
            self.record_grab(
                surface.clone(),
                Grab::Touch {
                    device,
                    slot,
                    point,
                },
            );
        }

        for touch in &mut self.seat.touches {
            if !touch.object.id().same_client_as(&surface.id()) {
                continue;
            }

            let id = touch.next_id;
            touch.next_id = id.wrapping_add(1);
            touch.object.down(self.serial, time, &surface, id, x, y);
            touch.contacts.push(Contact {
                device,
                slot,
                id,
                surface: surface.clone(),
            });
            touch.pending = true;
        }
    }

    fn touch_motion(&mut self, device: usize, slot: u32, time: u32, point: (f64, f64)) {
        if self.dnd_touch_motion(device, slot, time, point) {
            return;
        }

        for touch in &mut self.seat.touches {
            let Some(contact) = touch
                .contacts
                .iter()
                .find(|c| c.device == device && c.slot == slot)
            else {
                continue;
            };
            let Some(surface) = self
                .surfaces
                .iter()
                .find(|s| s.obj == contact.surface && s.rect.is_some())
            else {
                touch.cancel();
                continue;
            };
            let rect = surface.buffer_rect();
            let (x, y) = surface.scale.local_point(point, (rect.x, rect.y));

            touch.object.motion(time, contact.id, x, y);
            touch.pending = true;
        }
    }

    fn touch_up(&mut self, device: usize, slot: u32, time: u32) {
        if self.dnd_touch_end(device, Some(slot)) {
            return;
        }

        self.serial = self.serial.wrapping_add(1);

        for touch in &mut self.seat.touches {
            if let Some(index) = touch
                .contacts
                .iter()
                .position(|c| c.device == device && c.slot == slot)
            {
                let contact = touch.contacts.swap_remove(index);
                touch.object.up(self.serial, time, contact.id);
                touch.pending = true;
            }
        }
    }

    pub(crate) fn cancel_touch_device(&mut self, device: usize) {
        self.dnd_touch_end(device, None);

        for touch in &mut self.seat.touches {
            if touch.contacts.iter().any(|c| c.device == device) {
                touch.cancel();
            }
        }
    }

    pub(crate) fn cancel_touches(&mut self) {
        for touch in &mut self.seat.touches {
            touch.cancel();
        }
    }

    pub(crate) fn cleanup_touch(&mut self) {
        self.seat.touches.retain_mut(|touch| {
            if touch.contacts.iter().any(|c| !c.surface.is_alive()) {
                touch.cancel();
            }

            touch.object.is_alive()
        });
    }
}
