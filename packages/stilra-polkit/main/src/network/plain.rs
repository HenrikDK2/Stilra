//! The same card for prompts that are not NetworkManager secrets (keyring unlock).

use super::{Dialog, SecretField};
use std::{cell::RefCell, io, ops::ControlFlow, os::fd::BorrowedFd};
use stilra_app::{overlay::Overlay, text_field::Credential};
use stilra_ui::{IconKind, Rect, TextEdit};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Edit,
    Submit,
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum EmptyPolicy {
    RequireNonEmpty,
    AllowEmpty,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    Submit,
    Cancel,
}

impl Dialog {
    /// A card with one masked field per label.
    pub(crate) fn plain(
        title: &'static str,
        subtitle: String,
        message: Option<String>,
        labels: &[&str],
        submit: String,
    ) -> Self {
        Self {
            title,
            submit,
            reserve_error: labels.len() > 1,
            empty_policy: EmptyPolicy::AllowEmpty,
            connection: subtitle,
            challenge: message,
            icon: IconKind::Lock,
            identity: None,
            identity_label: "",
            fields: labels
                .iter()
                .map(|label| SecretField {
                    label: (*label).into(),
                    echo: false,
                    value: Credential::field(2048),
                })
                .collect(),
            remember: None,
            busy: false,
            error: None,
            action: Action::Edit,
            dirty: true,
            focus: 0,
            controls: RefCell::new(vec![Rect::default(); labels.len() + 2]),
        }
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &TextEdit<Credential>> {
        self.fields.iter().map(|field| &field.value)
    }

    /// The button the user pressed since the last call.
    pub(crate) fn chosen(&mut self) -> Option<Choice> {
        match std::mem::replace(&mut self.action, Action::Edit) {
            Action::Submit => Some(Choice::Submit),
            Action::Cancel => Some(Choice::Cancel),
            Action::Edit => None,
        }
    }

    pub(crate) fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub(crate) fn reject(&mut self, error: &'static str) {
        self.error = Some(error);
        self.dirty = true;
    }

    /// Run the card until `update` breaks. `update` also reports whether to repaint.
    pub(crate) fn show(
        &mut self,
        name: &str,
        wake: BorrowedFd<'_>,
        mut update: impl FnMut(&mut Self) -> ControlFlow<(), bool>,
    ) -> io::Result<()> {
        let result = Overlay::dialog(name, self.size()).wake_on(wake).run_edit(
            self,
            |size| size,
            (
                |dialog: &mut Dialog, input, _| dialog.input(input),
                Dialog::hit,
            ),
            |dialog| update(dialog),
            (
                |dialog, brush, size, focused, pointer| {
                    dialog.paint(brush, *size, focused, pointer);
                },
                Dialog::overlay_field,
            ),
        );

        result
            .map(drop)
            .map_err(|error| io::Error::other(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_keyring_dialog_allows_empty_password_submission() {
        let dialog = Dialog::plain(
            "Create keyring",
            "Default keyring".into(),
            None,
            &["Password", "Confirm password"],
            "Continue".into(),
        );
        assert!(dialog.complete());
    }
}
