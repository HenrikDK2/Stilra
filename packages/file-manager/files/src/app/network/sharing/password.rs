//! A separate account-wide operation. Only the worker receives the new secret.
mod pointer;
#[cfg(test)]
mod tests;

use crate::app::bindings;
use files_ops::devices::sharing::{PASSWORD_BYTES, SecretInput};
use stilra_app::{
    text_field::{self, Credential},
    ui::{
        Brush, IconKind, Rect, Text, TextEdit,
        interact::{FocusRing, PointerFeedback, PointerHit, State},
        widgets::{
            Button, DialogActions, DialogHeading, FormNotice, LabeledInput, Modal, TextField,
        },
    },
    wl::{BUTTON_LEFT, KeyEvent, PointerEvent},
};
use stilra_sys::{secret, time::monotonic_ns};

const NEW: usize = 0;
const CONFIRM: usize = 1;
const CANCEL: usize = 2;
const SUBMIT: usize = 3;

pub(super) enum Decision {
    Cancel,
    Submit(SecretInput),
}

pub(super) struct Password {
    account: String,
    explanation: String,
    fields: [TextEdit<Credential>; 2],
    focus: FocusRing<4>,
    pointer: PointerFeedback<usize>,
    sample: u64,
    protected: bool,
    busy: bool,
    attempted: bool,
    failure: Option<&'static str>,
}

fn modal(bounds: Rect) -> Modal {
    Modal::at(Modal::centered(bounds, 548, 396), 1)
}

fn row(card: Modal, y: i32, height: i32) -> Rect {
    let area = card.title();
    Rect::new(area.x, area.y + y, area.width, height)
}

fn field(card: Modal, index: usize) -> LabeledInput<'static> {
    let name = ["New password", "Confirm password"][index];
    LabeledInput::new(row(card, 124 + index as i32 * 72, 56), name)
}

impl Password {
    pub(super) fn new(login: String, host: &str) -> Self {
        Self {
            account: format!("{login} on {host}"),
            explanation: format!(
                "This updates your password for all Samba shares on {host}, even if you cancel folder changes. Your Linux password stays the same."
            ),
            // Retain one extra UTF-8 character to signal an overlong input.
            fields: std::array::from_fn(|_| Credential::field(PASSWORD_BYTES + 4)),
            focus: FocusRing::new(NEW),
            pointer: PointerFeedback::default(),
            sample: u64::MAX,
            protected: secret::disable_dumps().is_ok(),
            busy: false,
            attempted: false,
            failure: None,
        }
    }

    fn valid(&self) -> bool {
        let [first, second] = &self.fields;
        self.protected
            && !self.busy
            && !first.is_empty()
            && first.value().len() <= PASSWORD_BYTES
            && first.value() == second.value()
    }

    fn error(&self) -> Option<&'static str> {
        if !self.protected {
            return Some("Couldn’t protect the password. Restart Files.");
        }
        let [first, second] = &self.fields;
        if self.fields.iter().any(|f| f.value().len() > PASSWORD_BYTES) {
            return Some("Password exceeds 254 bytes.");
        }
        if !second.is_empty()
            && first.value() != second.value()
            && (self.attempted
                || self.focus.stop() != CONFIRM
                || second.value().chars().count() >= first.value().chars().count())
        {
            return Some("Passwords don’t match. Try again.");
        }
        self.failure
    }

    fn activate(&mut self, stop: usize) -> Option<Decision> {
        if self.busy {
            return None;
        }
        if stop == CANCEL {
            self.blur();
            return Some(Decision::Cancel);
        }
        if stop == NEW {
            self.focus.goto(CONFIRM, monotonic_ns());
        } else if self.valid() {
            self.busy = true;
            let input = self.fields[NEW].consume(|field| {
                std::mem::replace(field.input(), SecretInput::new(PASSWORD_BYTES + 4))
            });
            self.blur();
            return Some(Decision::Submit(input));
        } else if stop == CONFIRM {
            self.attempted = true;
            if self.fields[NEW].is_empty() {
                self.focus.goto(NEW, monotonic_ns());
            }
        }
        None
    }

    pub(super) fn key(&mut self, event: KeyEvent) -> Option<Decision> {
        if self.busy {
            return None;
        }
        let now = monotonic_ns();
        self.focus.key(now);
        let stop = self.focus.stop();
        match event.sym {
            bindings::ESC if !event.repeated => return self.activate(CANCEL),
            bindings::TAB | 0xfe20 => {
                let allowed = [self.protected, self.protected, true, self.valid()];
                self.focus.tab(
                    event.mods.shift() || event.sym == 0xfe20,
                    |i| allowed[i],
                    now,
                );
            }
            bindings::ENTER if !event.repeated => return self.activate(stop),
            0x20 if stop >= CANCEL && !event.repeated => return self.activate(stop),
            _ if self.protected
                && stop < CANCEL
                && text_field::key(&mut self.fields[stop], event) =>
            {
                self.failure = None;
                self.attempted = false;
            }
            _ => {}
        }
        None
    }

    pub(super) fn reset_pointer(&mut self) {
        self.pointer = PointerFeedback::default();
    }

    pub(super) fn blur(&mut self) {
        for edit in &mut self.fields {
            edit.clear();
            edit.stop_caret();
        }
        self.attempted = false;
        self.focus = FocusRing::new(NEW);
        self.reset_pointer();
    }

    pub(super) fn failed(&mut self, reason: &'static str) {
        self.blur();
        self.busy = false;
        self.failure = Some(reason);
    }

    pub(super) fn caret_deadline(&mut self, now: u64) -> (Option<u64>, Option<Rect>) {
        if !self.busy
            && self.protected
            && let Some(edit) = self.fields.get_mut(self.focus.stop())
        {
            return text_field::advance(edit, true, now);
        }
        (None, None)
    }

    pub(super) fn advance(&mut self, now: u64, animate: bool) -> bool {
        self.sample = if animate { now } else { u64::MAX };
        animate && (self.focus.moving(now) || self.pointer.moving(now, |_| true))
    }

    pub(super) fn paint(&self, brush: &mut Brush, bounds: Rect) {
        let card = modal(bounds);
        card.paint_card(brush);
        DialogHeading::new(IconKind::Lock, "Set my Samba password", &self.account)
            .wrap(brush, card.title().width)
            .paint(brush, row(card, 0, 44));
        Modal::paint_body(brush, &self.explanation, row(card, 60, 60), 3);
        let error = self.error();
        for (i, edit) in self.fields.iter().enumerate() {
            let label = field(card, i);
            label.paint_label(brush);
            let invalid = edit.value().len() > PASSWORD_BYTES
                || (i == CONFIRM && error.is_some() && !edit.is_empty());
            TextField::new(label.input().offset(0, 4))
                .rounded(8, 12)
                .password(true)
                .error(invalid)
                .paint(
                    brush,
                    edit,
                    self.protected && !self.busy && self.focus.stop() == i,
                );
        }
        let notice = row(card, 268, 24);
        if let Some(message) = error {
            FormNotice::Error(message).paint(brush, notice);
        } else {
            brush.label_left(
                "Requires administrator approval.",
                Modal::BODY,
                notice,
                brush.theme.text2,
            );
        }
        let buttons = card.buttons();
        if self.busy {
            let state = State {
                disabled: true,
                ..State::default()
            };
            Button::new(buttons[0], "Cancel")
                .radius(8)
                .paint(brush, state);
            Button::new(buttons[1], "Setting…")
                .radius(8)
                .primary()
                .paint(brush, state);
        } else {
            DialogActions::new("Set password")
                .enabled(self.valid())
                .focus_rings(Some(
                    [CANCEL, SUBMIT].map(|i| self.focus.amount(i, self.sample)),
                ))
                .pointer_tint([CANCEL, SUBMIT].map(|i| self.pointer.amount(i, self.sample)))
                .paint_in(brush, buttons);
        }
    }
}
