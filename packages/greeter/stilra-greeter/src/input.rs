//! Keyboard traversal, pointer hit testing, and answers to PAM prompts.

use super::{App, Stage, auth};
use stilra_app::lock_screen::sign_in::{Control, Layout};
use stilra_app::text_field::{self, Credential};
use stilra_greetd::Prompt;
use stilra_login::PowerAction;
use stilra_wlclient::{
    KeyEvent, KeyMods, OutputId, PointerEvent, Seat, SeatHandler,
    wayland_client::protocol::wl_surface::WlSurface,
};

pub(super) const ESCAPE: u32 = 1;
pub(super) const TAB: u32 = 15;
pub(super) const ENTER: u32 = 28;
pub(super) const KEYPAD_ENTER: u32 = 96;
const LEFT: u32 = 105;
const RIGHT: u32 = 106;
pub(super) const UP: u32 = 103;
pub(super) const DOWN: u32 = 108;
const PRIMARY_BUTTON: u32 = 272;
pub(super) const MAX_ANSWER: usize = 4096;

impl App {
    pub(super) fn answer_focused(&self) -> bool {
        self.focus == Control::Answer
            && self.picker.is_none()
            && self.menu.is_none()
            && self.enabled().any(|control| control == Control::Answer)
    }

    fn activate(&mut self) {
        if !self.enabled().any(|control| control == self.focus) {
            return;
        }

        match (self.stage, self.focus) {
            (Stage::Choose, Control::User) => self.open_accounts(),
            (Stage::Choose, Control::Session) => self.menu = Some(self.session),
            (Stage::Choose, Control::Answer | Control::Submit) => {
                if let Some(user) = self.selected_user() {
                    let request = auth::Request::Create {
                        user: user.name.clone(),
                        password: std::mem::replace(
                            &mut self.secret,
                            Credential::field(MAX_ANSWER * 4),
                        ),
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

        self.screens.invalidate();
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

        self.screens.invalidate();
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
            self.screens.invalidate();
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
            self.screens.invalidate();
        }
    }

    fn menu_key(&mut self, mut cursor: usize, event: KeyEvent) {
        match event.key {
            ENTER | KEYPAD_ENTER => self.select_session(cursor),
            ESCAPE => self.menu = None,
            TAB => {
                self.menu = None;
                self.traverse(event.mods.shift());
            }
            UP | DOWN | LEFT | RIGHT => {
                let direction = if matches!(event.key, UP | LEFT) {
                    -1
                } else {
                    1
                };
                cycle(&mut cursor, self.sessions.len(), direction);
                self.menu = Some(cursor);
            }
            _ => return,
        }

        self.screens.invalidate();
    }

    fn select_session(&mut self, index: usize) {
        self.session = index;
        self.menu = None;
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

            self.screens.invalidate();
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
        if self.picker.is_some() {
            self.accounts_key(event);
            return;
        }

        if let Some(cursor) = self.menu {
            self.menu_key(cursor, event);
            return;
        }

        match event.key {
            TAB => self.traverse(event.mods.shift()),
            ENTER | KEYPAD_ENTER => self.activate(),
            LEFT | RIGHT if self.stage == Stage::Choose && self.focus != Control::Answer => {
                self.move_account(if event.key == LEFT { -1 } else { 1 });
            }
            ESCAPE => self.escape(),
            _ => self.edit(event),
        }
    }

    fn modifiers_changed(&mut self, _: OutputId, mods: KeyMods) {
        if self.caps != mods.caps() {
            self.caps = mods.caps();
            self.screens.invalidate();
        }
    }

    fn keyboard_leave(&mut self, _: OutputId) {
        self.secret.stop_caret();

        if let Some(picker) = &mut self.picker {
            picker.field().stop_caret();
        }

        self.screens.invalidate();
    }

    fn pointer_event(&mut self, output: OutputId, event: PointerEvent) {
        if self.seat.keyboard_focus() == Some(output) {
            let edit = if let Some(picker) = &mut self.picker {
                self.painting.text_pointer(picker.field(), event)
            } else {
                self.answer_focused() && self.painting.text_pointer(&mut self.secret, event)
            };

            if edit {
                self.screens.invalidate();
                return;
            }
        }

        let PointerEvent::Button {
            button: PRIMARY_BUTTON,
            pressed: false,
            x,
            y,
        } = event
        else {
            return;
        };
        let Some(size) = self.screens.size(output) else {
            return;
        };

        let layout = Layout::new(size, self.suspend);
        let (x, y) = (x as i32, y as i32);

        if let Some(picker) = &self.picker {
            if let Some(action) = picker.view(&self.user_labels).hit(&layout, x, y) {
                self.account_action(action);
            }

            return;
        }

        if let Some(cursor) = self.menu.take() {
            if let Some(index) = layout.session_at(x, y, cursor, self.sessions.len()) {
                self.select_session(index);
            }

            self.screens.invalidate();
            return;
        }

        if self.stage == Stage::Choose
            && self.other.is_none()
            && let Some(position) = self
                .screens
                .view(output)
                .and_then(|view| view.account_position())
            && let Some(index) = layout.account_at(x, y, position, self.users.len())
        {
            self.switch_account(index);
            return;
        }

        let submit_visible = Self::answer(self.stage, &self.secret, self.caps).submit_visible();

        if let Some(control) = layout.hit(x, y, submit_visible)
            && self.enabled().any(|enabled| enabled == control)
        {
            self.focus = control;

            if control == Control::Answer {
                self.screens.invalidate();
            } else {
                self.activate();
            }
        }
    }
}
