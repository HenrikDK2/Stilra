use stilra_app::ui::{
    Brush, IconKind, Rect, Text,
    interact::State,
    widgets::{
        BUTTON, Button, ConfirmDialog, DialogActions, DialogHeading, FormNotice, LabeledInput,
        Modal, PropertyRow, TextField,
    },
};

use super::*;

const STOP: &str = "Stop sharing…";
const SETUP: &str = "Enable Samba usershares and allow your account to share folders. Set a Samba password to sign in remotely.";
const ADMIN: &str =
    "An administrator manages this share. Contact them to change access or stop sharing.";

pub(super) struct Layout {
    pub(super) modal: Modal,
    top: i32,
    pub(super) buttons: [Rect; 2],
}

impl Layout {
    fn row(&self, y: i32, height: i32) -> Rect {
        let title = self.modal.title();
        Rect::new(title.x, title.y + y, title.width, height)
    }

    pub(super) fn field(&self) -> LabeledInput<'static> {
        LabeledInput::new(self.row(self.top, 56), "Share name")
    }

    pub(super) fn property<'a>(&self, address: &'a str) -> PropertyRow<'a> {
        let mut row = self.row(self.top, 32);
        row.x -= 6;
        row.width += 12;
        PropertyRow::new(row, "SMB address", address, 0)
            .path()
            .value_style(Modal::BODY)
    }

    pub(super) fn hit(&self, dialog: &Sharing, text: &mut Text, at: (i32, i32)) -> Option<Control> {
        CONTROLS.into_iter().find(|&control| {
            if !dialog.enabled(control) {
                return false;
            }
            let target = match control {
                Secondary => self.buttons[0],
                Primary => self.buttons[1],
                Content if dialog.creating() => self.field().input(),
                Content => self
                    .property(&dialog.address().unwrap_or_default())
                    .target(text),
            };
            target.contains(at.0, at.1)
        })
    }
}

impl Sharing {
    fn confirmation(&self) -> (String, String) {
        let name = &self.share().expect("confirmed share").name;
        (
            format!("Stop sharing {name}?"),
            format!(
                "New connections to {name} will be blocked. Existing connections may stay open. Your files will remain on this computer."
            ),
        )
    }

    fn heading(&self) -> (&'static str, i32) {
        match self.failure {
            Some(Error::Setup) => ("Samba setup required", 228),
            Some(_) => ("Sharing unavailable", 228),
            None if self.creating() => ("Share on network", 292),
            None if self.share().is_some() => ("Shared on network", 240),
            None => ("Share on network", 228),
        }
    }

    pub(super) fn layout(&self, text: &mut Text, bounds: Rect) -> Layout {
        if self.confirming {
            let (title, body) = self.confirmation();
            let card = ConfirmDialog::new().card(text, bounds, &title, &body);
            let modal = Modal::at(card, 1);
            return Layout {
                modal,
                top: 0,
                buttons: modal.buttons(),
            };
        }
        let width = Modal::centered(bounds, 480, 0).width;
        let path = self.path.to_string_lossy();
        let lines = text
            .wrap(
                &path,
                Modal::BODY,
                Modal::wrap_width(Modal::inner(width) - 48),
                2,
            )
            .len();
        let extra = (lines.saturating_sub(1) as i32) * Modal::DETAIL_LINE;
        let modal = Modal::at(Modal::centered(bounds, width, self.heading().1 + extra), 1);
        let mut buttons = modal.buttons();
        if self.share().is_some_and(|s| s.owned) {
            let width = (text.measure(STOP, BUTTON) + 32).max(buttons[0].width);
            buttons[0].x = buttons[0].right() - width;
            buttons[0].width = width;
        }
        Layout {
            modal,
            top: 60 + extra,
            buttons,
        }
    }

    pub(in crate::app::network) fn paint(&self, brush: &mut Brush, bounds: Rect) {
        let layout = self.layout(brush.text, bounds);
        let rings = [Secondary, Primary].map(|c| self.focus.amount(c as usize, self.sample));
        let tint = [Secondary, Primary].map(|c| self.pointer.amount(c, self.sample));
        if self.confirming {
            let (title, body) = self.confirmation();
            let accept = if self.pending.is_some() {
                "Stopping…"
            } else {
                "Stop sharing"
            };
            ConfirmDialog::new()
                .destructive()
                .focus_rings(rings)
                .accept_enabled(self.enabled(Primary))
                .paint_card_feedback(brush, layout.modal.bounds(), (&title, &body), accept, tint);
            return;
        }

        layout.modal.paint_card(brush);
        let row = layout.row(0, layout.top - 16);
        DialogHeading::new(
            IconKind::Ethernet,
            self.heading().0,
            &self.path.to_string_lossy(),
        )
        .wrap(brush, row.width)
        .paint(brush, row);

        let actions = if self.creating() {
            self.paint_name(brush, &layout);
            if self.pending.is_some() {
                DialogActions::new("Share folder").busy("Sharing…")
            } else {
                DialogActions::new("Share folder").enabled(self.enabled(Primary))
            }
        } else if let Some(share) = self.share() {
            self.paint_share(brush, &layout, share);
            if !share.owned {
                Button::new(layout.buttons[1], "Done")
                    .primary()
                    .radius(8)
                    .focus_gap(0)
                    .focus_amount(rings[1])
                    .pointer_tint(tint[1])
                    .paint(brush, State::default());
                return;
            }
            DialogActions::new("Done").cancel(STOP)
        } else if matches!(self.pending, Some(Action::Inspect)) {
            Modal::paint_body(
                brush,
                "Checking sharing settings…",
                layout.row(layout.top, 60),
                3,
            );
            DialogActions::new("Try again").busy("Checking…")
        } else {
            let reason = match self.failure {
                Some(Error::Setup) => SETUP,
                Some(error) => error.message(),
                None => return,
            };
            Modal::paint_body(brush, reason, layout.row(layout.top, 60), 3);
            DialogActions::new("Try again")
        };
        actions
            .focus_rings(Some(rings))
            .pointer_tint(tint)
            .paint_in(brush, layout.buttons);
    }

    fn paint_name(&self, brush: &mut Brush, layout: &Layout) {
        let field = layout.field();
        field.paint_label(brush);
        let problem = self.invalid();
        let focused = self.focus.stop() == Content as usize && self.pending.is_none();
        TextField::new(field.input())
            .error(problem.is_some())
            .paint(brush, &self.name, focused);
        let row = layout.row(layout.top + 64, 20);
        if let Some(reason) = problem {
            FormNotice::Error(reason).paint(brush, row);
        } else if let Some(address) = self.address() {
            brush.label_left(&address, Modal::BODY, row, brush.theme.text2);
        } else {
            FormNotice::Info("SMB address unavailable").paint(brush, row);
        }
        Modal::paint_body(brush, ACCESS, layout.row(layout.top + 92, 40), 2);
    }

    fn paint_share(&self, brush: &mut Brush, layout: &Layout, share: &Share) {
        let address = self.address();
        let state = State {
            hover: self.pointer.hovered() == Some(Content),
            pressed: self.pointer.pressed() == Some(Content),
            focus: self.focus.amount(Content as usize, self.sample) > 0.,
            disabled: address.is_none(),
            ..State::default()
        };
        layout
            .property(address.as_deref().unwrap_or("Unavailable"))
            .feedback(self.copied)
            .paint(brush, state);
        let scope = if !share.owned {
            ADMIN
        } else if share.authenticated_read_only {
            ACCESS
        } else {
            "Samba controls who can access this shared folder."
        };
        Modal::paint_body(brush, scope, layout.row(layout.top + 40, 40), 2);
    }
}
