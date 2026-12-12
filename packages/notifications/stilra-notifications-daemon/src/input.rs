use crate::{toast::Command, view::State};
use stilra_keymap::keysyms;
use stilra_wlclient::{
    BUTTON_LEFT, KeyEvent, PointerEvent, Seat, SeatHandler,
    wayland_client::protocol::wl_surface::WlSurface,
};

stilra_wlclient::delegate_seat!(State);

impl State {
    fn activate(&mut self, command: Command) {
        match command {
            Command::Invoke(id, ref key) if key == "inline-reply" => {
                if self.reply.id() != Some(id) {
                    self.reply.open(id);
                    self.changed = true;
                }
            }
            Command::Reply(id, _) => {
                if let Some(command) = self.reply.submit(id) {
                    self.command = Some(command);
                    self.changed = true;
                }
            }
            Command::More => {
                self.revealed += crate::toast::REVEAL_STEP;
                self.changed = true;
            }
            command => self.command = Some(command),
        }
    }

    fn step_focus(&mut self, backwards: bool) {
        let count = self.stack.targets.len();
        let current = self.focus.current();
        let start = current.unwrap_or(if backwards {
            0
        } else {
            count.saturating_sub(1)
        });
        self.focus.set(
            (1..=count)
                .map(|step| {
                    if backwards {
                        (start + count - step) % count
                    } else {
                        (start + step) % count
                    }
                })
                .find(|&index| self.stack.targets[index].label.is_some()),
        );
    }
}

impl SeatHandler for State {
    type Key = u32;

    fn seat(&mut self) -> &mut Seat<u32> {
        &mut self.seat
    }

    fn focus_key(&self, surface: &WlSurface) -> Option<u32> {
        self.view.as_ref()?.hit(surface)
    }

    fn pointer_event(&mut self, _: u32, event: PointerEvent) {
        if let Some((x, y)) = event.position() {
            self.pointer_inside = true;
            let target = self.stack.hit(x, y);
            self.update_cursor(target);

            if self.pointer.hover(target).is_some() {
                self.repaint();
            }
        }

        match event {
            PointerEvent::Leave => {
                self.pointer_inside = false;
                self.pointer.hover(None);
                self.repaint();
            }
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: true,
                ..
            } => {
                self.focus.set(None);
                self.pointer.press();
                self.repaint();
            }
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: false,
                ..
            } => {
                if let Some(index) = self.pointer.release()
                    && let Some(target) = self.stack.targets.get(index)
                {
                    self.activate(target.command.clone());
                }

                self.repaint();
            }
            _ => {}
        }
    }

    fn key_event(&mut self, _: u32, key: KeyEvent) {
        match key.sym {
            keysyms::ESCAPE if self.reply.id().is_some() => {
                self.reply.close();
                self.changed = true;
            }
            keysyms::ESCAPE => {
                if let Some(command) = self.stack.targets.iter().find_map(|target| {
                    matches!(target.command, Command::Dismiss(_)).then(|| target.command.clone())
                }) {
                    self.activate(command);
                }
            }
            keysyms::RETURN if self.reply.id().is_some() => {
                self.activate(Command::Reply(self.reply.id().unwrap(), String::new()))
            }
            keysyms::TAB | 0xfe20 => self.step_focus(key.mods.shift()),
            keysyms::RETURN | 0x20 if self.reply.id().is_none() => {
                if let Some(target) = self
                    .focus
                    .current()
                    .and_then(|index| self.stack.targets.get(index))
                {
                    self.activate(target.command.clone());
                }
            }
            keysyms::BACKSPACE => self.reply.backspace(),
            _ => self.reply.type_text(key.text),
        }

        self.repaint();
    }

    fn keyboard_leave(&mut self, _: u32) {
        self.focus.set(None);
        self.repaint();
    }
}
