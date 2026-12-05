//! Keyboard traversal, pointer hit testing, and answers to PAM prompts.

use super::{App, Stage, auth};
use stilra_app::lock_screen::sign_in::{Control, Layout};
use stilra_greetd::Prompt;
use stilra_login::PowerAction;
use stilra_wlclient::{
    KeyEvent, KeyMods, OutputId, PointerEvent, Seat, SeatHandler,
    wayland_client::protocol::wl_surface::WlSurface,
};

const ESCAPE: u32 = 1;
const BACKSPACE: u32 = 14;
const TAB: u32 = 15;
const ENTER: u32 = 28;
const KEYPAD_ENTER: u32 = 96;
const LEFT: u32 = 105;
const RIGHT: u32 = 106;
const PRIMARY_BUTTON: u32 = 272;
const MAX_ANSWER: usize = 4096;

impl App {
    fn activate(&mut self, direction: isize) {
        match (self.stage, self.focus) {
            (Stage::Choose, Control::User) => cycle(&mut self.user, self.users.len(), direction),
            (Stage::Choose, Control::Session) => {
                cycle(&mut self.session, self.sessions.len(), direction)
            }
            (Stage::Choose, Control::Submit) => {
                if let Some(user) = self.users.get(self.user) {
                    self.request(auth::Request::Create(user.name.clone()));
                }
            }
            (Stage::Choose, Control::Reboot) => self.power(PowerAction::Reboot),
            (Stage::Choose, Control::PowerOff) => self.power(PowerAction::PowerOff),
            (Stage::Prompt(kind), Control::Answer | Control::Submit) => {
                let answer =
                    matches!(kind, Prompt::Secret | Prompt::Visible).then(|| self.secret.reveal());
                self.request(auth::Request::Answer(answer));
            }
            _ => {}
        }

        self.screens.invalidate();
    }

    fn traverse(&mut self, backwards: bool) {
        let controls = self.enabled();
        let Some(mut index) = controls.iter().position(|&id| id == self.focus) else {
            return;
        };

        cycle(&mut index, controls.len(), if backwards { -1 } else { 1 });
        self.focus = controls[index];
        self.screens.invalidate();
    }

    fn edit(&mut self, event: KeyEvent) {
        if self.focus != Control::Answer
            || !matches!(self.stage, Stage::Prompt(Prompt::Secret | Prompt::Visible))
        {
            return;
        }

        if event.key == BACKSPACE {
            self.secret.pop();
        } else if let Some(letter) = event.text
            && !letter.is_control()
            && !event.mods.ctrl()
            && self.secret.len() < MAX_ANSWER
        {
            self.secret.push(letter);
        } else {
            return;
        }

        self.screens.invalidate();
    }
}

fn cycle(index: &mut usize, len: usize, direction: isize) {
    if len != 0 {
        *index = (*index as isize + direction).rem_euclid(len as isize) as usize;
    }
}

impl SeatHandler for App {
    type Key = OutputId;

    fn seat(&mut self) -> &mut Seat<OutputId> {
        &mut self.seat
    }

    fn focus_key(&self, surface: &WlSurface) -> Option<OutputId> {
        self.screens.hit(surface)
    }

    fn key_event(&mut self, _: OutputId, event: KeyEvent) {
        match event.key {
            TAB => self.traverse(event.mods.shift()),
            ENTER | KEYPAD_ENTER => self.activate(1),
            LEFT | RIGHT if matches!(self.focus, Control::User | Control::Session) => {
                self.activate(if event.key == LEFT { -1 } else { 1 });
            }
            ESCAPE if matches!(self.stage, Stage::Prompt(_)) => self.request(auth::Request::Cancel),
            _ => self.edit(event),
        }
    }

    fn modifiers_changed(&mut self, _: OutputId, mods: KeyMods) {
        if self.caps != mods.caps() {
            self.caps = mods.caps();
            self.screens.invalidate();
        }
    }

    fn pointer_event(&mut self, output: OutputId, event: PointerEvent) {
        if let PointerEvent::Button {
            button: PRIMARY_BUTTON,
            pressed: false,
            x,
            y,
        } = event
            && let Some(size) = self.screens.size(output)
            && let Some(control) = Layout::new(size).hit(x as i32, y as i32)
            && self.enabled().contains(&control)
        {
            self.focus = control;

            if control == Control::Answer {
                self.screens.invalidate();
            } else {
                self.activate(1);
            }
        }
    }
}
