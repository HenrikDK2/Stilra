use crate::{
    toast::{Command, Stack},
    view::State,
};
use stilra_keymap::keysyms;
use stilra_ui::interact::{Focus, Interact};
use stilra_wlclient::{
    BUTTON_LEFT, KeyEvent, PointerEvent, Seat, SeatHandler,
    wayland_client::protocol::wl_surface::WlSurface,
};

stilra_wlclient::delegate_seat!(State);

impl State {
    pub(super) fn track_pointer(&mut self, (x, y): (f64, f64)) {
        let hit = self.reply.hit(&self.stack, x, y);
        self.update_cursor(hit);
        if self.pointer.hover(hit.action()).is_some() {
            self.repaint();
        }
    }

    fn activate(&mut self, command: Command) {
        match command {
            Command::Invoke(id, ref key) if key == "inline-reply" => {
                if self.reply.id() != Some(id) {
                    self.focus.set(None);
                    self.reply.open(id);
                    self.changed = true;
                }
            }
            Command::Reply(id, _) => {
                if let Some(command) = self.reply.submit(id) {
                    self.commands.push_back(command);
                    self.changed = true;
                }
            }
            Command::More => {
                self.revealed += crate::toast::REVEAL_STEP;
                self.changed = true;
            }
            command => self.commands.push_back(command),
        }
    }
}

impl Stack {
    /// A target index must never transfer a held press or focus to another action.
    pub(super) fn forget_replaced(&self, next: &Self, pointer: &mut Interact, focus: &mut Focus) {
        for (index, previous) in self.targets.iter().enumerate() {
            if Some(&previous.command) != next.targets.get(index).map(|target| &target.command) {
                pointer.forget(index);
                focus.forget(index);
            }
        }
    }

    /// An open editor is a tab stop between the last and first buttons.
    fn next_button(
        &self,
        current: Option<usize>,
        backwards: bool,
        replying: bool,
    ) -> Option<usize> {
        let count = self.targets.len();
        let stops = count + usize::from(replying);
        let start = current.unwrap_or(if replying || backwards {
            count
        } else {
            count.saturating_sub(1)
        });
        for step in 1..=stops {
            let index = if backwards {
                (start + stops - step) % stops
            } else {
                (start + step) % stops
            };
            let target = self.targets.get(index)?;
            if target.label.is_some() || target.command == Command::More {
                return Some(index);
            }
        }
        None
    }

    fn key_command(&self, button: Option<usize>, recipient: Option<u32>) -> Option<Command> {
        if let Some(index) = button {
            return self.targets.get(index).map(|target| target.command.clone());
        }
        recipient.map(|id| Command::Reply(id, String::new()))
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
            self.track_pointer((x, y));
        }

        if self.reply.pointer(&mut self.text, event) {
            self.repaint();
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
        let button = self.focus.current();
        let recipient = self.reply.id();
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
            keysyms::TAB | keysyms::ISO_LEFT_TAB => {
                self.focus.set(self.stack.next_button(
                    button,
                    key.mods.reverse_tab(key.sym),
                    recipient.is_some(),
                ));
            }
            keysyms::SPACE if button.is_none() => self.reply.key(key),
            keysyms::RETURN | keysyms::KP_ENTER | keysyms::SPACE => {
                if let Some(command) = self.stack.key_command(button, recipient) {
                    self.activate(command);
                }
            }
            _ if button.is_none() => self.reply.key(key),
            _ => {}
        }

        self.repaint();
    }

    fn keyboard_leave(&mut self, _: u32) {
        self.focus.set(None);
        self.repaint();
    }
}

#[test]
fn tab_visits_the_editor_and_enter_activates_the_focused_button() {
    use crate::toast::Target;
    let target = |command, label: Option<&str>| Target {
        card: 7,
        area: Default::default(),
        command,
        label: label.map(str::to_owned),
    };
    let stack = Stack {
        targets: vec![
            target(Command::Reply(7, String::new()), Some("Send")),
            target(Command::Dismiss(7), Some("Dismiss")),
            target(Command::Invoke(7, "default".into()), None),
        ],
        ..Default::default()
    };
    let send = stack.next_button(None, false, true);
    assert_eq!(send, Some(0));
    let dismiss = stack.next_button(send, false, true);
    assert_eq!(dismiss, Some(1));
    assert_eq!(stack.next_button(None, true, true), dismiss);
    assert!(matches!(
        stack.key_command(dismiss, Some(7)),
        Some(Command::Dismiss(7))
    ));
    assert_eq!(stack.next_button(dismiss, false, true), None);
    assert_eq!(stack.next_button(send, true, true), None);
    assert!(matches!(
        stack.key_command(None, Some(7)),
        Some(Command::Reply(7, _))
    ));
    assert_eq!(stack.next_button(dismiss, false, false), send);
    assert_eq!(stack.next_button(None, true, false), dismiss);
    assert_eq!(stack.next_button(None, false, false), send);
    assert_eq!(Stack::default().next_button(None, false, false), None);
}

#[test]
fn replacing_a_toast_under_a_held_pointer_cannot_activate_its_successor() {
    use crate::{reply::Reply, toast::Target};
    use stilra_ui::Rect;
    let card = |id, x| Stack {
        targets: vec![Target {
            card: id,
            command: Command::Dismiss(id),
            area: Rect::new(x, 0, 24, 24),
            label: None,
        }],
        ..Stack::default()
    };
    let reply = Reply::default();
    let hover = |stack: &Stack| reply.hit(stack, 12., 12.).action();
    let mut pointer = Interact::default();
    let mut focus = Focus::default();
    let old = card(1, 0);
    pointer.hover(hover(&old));
    pointer.press();
    focus.set(Some(0));

    let next = card(2, 0);
    old.forget_replaced(&next, &mut pointer, &mut focus);
    pointer.hover(hover(&next));
    assert_eq!(pointer.hovered(), Some(0));
    assert_eq!(focus.current(), None);
    assert_eq!(pointer.release(), None);

    pointer.hover(hover(&card(2, 24)));
    assert_eq!(pointer.hovered(), None);
    pointer.hover(hover(&next));
    pointer.press();
    next.forget_replaced(&next, &mut pointer, &mut focus);
    assert_eq!(pointer.release(), Some(0));
}

#[test]
fn more_is_a_keyboard_stop_and_command() {
    let stack = crate::slide_fixture::Slide::arrival().stack;
    let more = stack.next_button(None, true, false);
    assert!(matches!(stack.key_command(more, None), Some(Command::More)));
}
