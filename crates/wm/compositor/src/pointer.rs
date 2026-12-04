use crate::state::State;
use wayland_server::{Resource, protocol::wl_pointer as server_pointer};
use wm_core::layout::Rect;
impl State {
    pub fn pointer_button(&mut self, time: u32, button: u32, value: server_pointer::ButtonState) {
        let down = value == server_pointer::ButtonState::Pressed;

        if down && self.drag.is_none() {
            self.route_pointer(time, false);
        }

        if self.drag_button(button, value == server_pointer::ButtonState::Pressed) {
            return;
        }

        if value == server_pointer::ButtonState::Pressed {
            self.grab_serial = Some(self.serial);

            if self.focused != self.host.over && self.dismiss_popup() {
                return;
            }

            self.focus_clicked_layer();
        }

        for p in self.pointer_targets() {
            p.button(self.serial, time, button, value);

            if p.version() >= 5 {
                p.frame()
            }
        }

        if !down && self.drag.is_none() {
            self.route_pointer(time, false);
        }
    }

    pub fn pointer_targets(&self) -> impl Iterator<Item = &server_pointer::WlPointer> {
        self.pointers.iter().filter(|p| {
            self.host
                .over
                .as_ref()
                .is_some_and(|s| p.id().same_client_as(&s.id()))
        })
    }

    pub(crate) fn pointer_leave(&mut self) {
        if let Some(old) = &self.host.over
            && old.is_alive()
        {
            for p in self.pointer_targets() {
                p.leave(self.serial, old);

                if p.version() >= 5 {
                    p.frame()
                }
            }
        }

        self.host.over = None;
    }

    pub fn motion(&mut self, time: u32, x: f64, y: f64) {
        self.host.position = (x, y);

        if self.drag_motion(x as i32, y as i32) {
            return;
        }

        self.route_pointer(time, true);
    }

    fn route_pointer(&mut self, time: u32, send_motion: bool) {
        let (x, y) = self.host.position;
        let point = Rect::new(x.floor() as i32, y.floor() as i32, 1, 1);
        let target = self
            .surfaces
            .iter()
            .filter(|s| s.rect.is_some_and(|r| r.clip(point) == point))
            .max_by_key(|s| {
                (
                    s.stack,
                    self.model.stack().position(|id| Some(id) == s.stack_root),
                )
            })
            .map(|s| (s.obj.clone(), s.content()));

        if self.host.over.as_ref() != target.as_ref().map(|(s, _)| s) {
            self.pointer_leave();

            if let Some((obj, r)) = target {
                self.host.over = Some(obj.clone());

                for p in self.pointer_targets() {
                    p.enter(self.serial, &obj, x - f64::from(r.x), y - f64::from(r.y));

                    if p.version() >= 5 {
                        p.frame()
                    }
                }
            }
        } else if send_motion && let Some((_, r)) = target {
            for p in self.pointer_targets() {
                p.motion(time, x - f64::from(r.x), y - f64::from(r.y));

                if p.version() >= 5 {
                    p.frame()
                }
            }
        }
    }
}
