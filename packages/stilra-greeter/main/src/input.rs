//! Keyboard traversal, pointer hit testing, and answers to PAM prompts.

use super::{App, Stage, auth};
use stilra_app::text_field::{self, Credential};
use stilra_greetd::Prompt;
use stilra_input::keys::{
    KEY_DOWN, KEY_ENTER, KEY_ESC, KEY_KEYPAD_ENTER, KEY_LEFT, KEY_RIGHT, KEY_SPACE, KEY_TAB, KEY_UP,
};
use stilra_lock_screen::sign_in::Control;
use stilra_login::PowerAction;
use stilra_wlclient::{
    KeyEvent, KeyMods, OutputId, PointerEvent, Seat, SeatHandler,
    wayland_client::protocol::wl_surface::WlSurface,
};

pub(super) const MAX_ANSWER: usize = 4096;

impl App {
    pub(super) fn answer_focused(&self) -> bool {
        self.focus == Control::Answer
            && self.accounts.picker.is_none()
            && self.sessions.menu.is_none()
            && self.enabled().any(|control| control == Control::Answer)
    }

    pub(super) fn activate(&mut self) {
        if !self.enabled().any(|control| control == self.focus) {
            return;
        }

        match (self.stage, self.focus) {
            (Stage::Choose, Control::User) => self.open_accounts(),
            (Stage::Choose, Control::Session) => self.sessions.menu = Some(self.sessions.selected),
            (Stage::Choose, Control::Answer | Control::Submit) => {
                if let Some(user) = self.selected_user() {
                    let user = user.name.clone();
                    let password =
                        std::mem::replace(&mut self.secret, Credential::field(MAX_ANSWER * 4));
                    let request = auth::Request::Create {
                        user,
                        password: (!password.is_empty()).then_some(password),
                    };

                    self.request(request);
                }
            }
            (Stage::Choose, Control::Suspend) => self.power(PowerAction::Suspend),
            (Stage::Choose, Control::Reboot) => self.power(PowerAction::Reboot),
            (Stage::Choose, Control::PowerOff) => self.power(PowerAction::PowerOff),
            (Stage::Prompt(kind), Control::Answer | Control::Submit) => {
                let answer = matches!(kind, Prompt::Secret | Prompt::Visible).then(|| {
                    std::mem::replace(&mut self.secret, Credential::field(MAX_ANSWER * 4))
                });
                self.request(auth::Request::Answer(answer));
            }
            _ => {}
        }

        self.screens.invalidate_content();
    }

    pub(super) fn traverse(&mut self, backwards: bool) {
        let next = if backwards {
            self.enabled()
                .take_while(|&control| control != self.focus)
                .last()
                .or_else(|| self.enabled().last())
        } else {
            self.enabled()
                .skip_while(|&control| control != self.focus)
                .nth(1)
                .or_else(|| self.enabled().next())
        };

        if let Some(control) = next {
            self.focus = control;
        }

        self.screens.invalidate_content();
    }

    fn edit(&mut self, event: KeyEvent) {
        if self.focus != Control::Answer
            || !matches!(
                self.stage,
                Stage::Choose | Stage::Prompt(Prompt::Secret | Prompt::Visible)
            )
            || self.selected_user().is_none()
        {
            return;
        }

        if let Some(clipboard) = &mut self.clipboard
            && clipboard.key(
                &self.queue,
                self.seat.serial(),
                &mut self.secret,
                event,
                self.stage == Stage::Prompt(Prompt::Visible),
            )
        {
            self.screens.invalidate_content();
            return;
        }

        if self.secret.value().len() >= MAX_ANSWER
            && self.secret.value().chars().count() >= MAX_ANSWER
            && self.secret.selection().is_empty()
            && event.text.is_some_and(|character| !character.is_control())
            && !event.mods.ctrl()
        {
            return;
        }

        if text_field::key(&mut self.secret, event) {
            self.screens.invalidate_content();
        }
    }

    fn menu_key(&mut self, mut cursor: usize, event: KeyEvent) {
        match event.key {
            KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE => self.select_session(cursor),
            KEY_ESC => self.sessions.menu = None,
            KEY_TAB => {
                self.sessions.menu = None;
                self.traverse(event.mods.shift());
            }
            KEY_UP | KEY_DOWN | KEY_LEFT | KEY_RIGHT => {
                let direction = if matches!(event.key, KEY_UP | KEY_LEFT) {
                    -1
                } else {
                    1
                };
                cycle(&mut cursor, self.sessions.list.len(), direction);
                self.sessions.menu = Some(cursor);
            }
            _ => return,
        }

        self.screens.invalidate_content();
    }

    pub(super) fn select_session(&mut self, index: usize) {
        self.sessions.selected = index;
        self.sessions.menu = None;
        self.focus = Control::Answer;
    }

    fn escape(&mut self) {
        if self.secret.is_empty() && matches!(self.stage, Stage::Prompt(_)) {
            self.request(auth::Request::Cancel);
        } else if matches!(self.stage, Stage::Choose | Stage::Prompt(_)) {
            self.secret.clear();

            if self.enabled().any(|control| control == Control::Answer) {
                self.focus = Control::Answer;
            }

            self.screens.invalidate_content();
        }
    }
}

pub(super) fn cycle(index: &mut usize, len: usize, direction: isize) {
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
        if self.accounts.picker.is_some() {
            self.accounts_key(event);
            return;
        }

        if let Some(cursor) = self.sessions.menu {
            self.menu_key(cursor, event);
            return;
        }

        match event.key {
            KEY_TAB => self.traverse(event.mods.shift()),
            KEY_ENTER | KEY_KEYPAD_ENTER if matches!(self.stage, Stage::Reading(_)) => {
                // A held Enter is still the one that sent the password.
                if !event.repeated {
                    self.start_session();
                }
            }
            KEY_ENTER | KEY_KEYPAD_ENTER => self.activate(),
            KEY_SPACE if self.focus != Control::Answer => self.activate(),
            KEY_LEFT | KEY_RIGHT
                if self.stage == Stage::Choose && self.focus != Control::Answer =>
            {
                self.move_account(if event.key == KEY_LEFT { -1 } else { 1 });
            }
            KEY_ESC => self.escape(),
            _ => self.edit(event),
        }
    }

    fn modifiers_changed(&mut self, _: OutputId, mods: KeyMods) {
        if self.caps != mods.caps() {
            self.caps = mods.caps();
            self.screens.invalidate_content();
        }
    }

    fn keyboard_leave(&mut self, _: OutputId) {
        self.secret.stop_caret();

        if let Some(picker) = &mut self.accounts.picker {
            picker.field().stop_caret();
        }

        self.screens.invalidate_content();
    }

    fn pointer_event(&mut self, output: OutputId, event: PointerEvent) {
        self.sign_in_pointer(output, event);
    }
}
