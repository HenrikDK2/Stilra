use super::*;
use stilra_app::ui::{
    Brush,
    interact::State,
    text::Style,
    widgets::{Button, Dropdown, Modal, Segmented},
};

impl Sharing {
    pub(super) fn state(&self, control: Control) -> State {
        let target = Target::Button(control);
        State {
            focus: self.focus.amount(control as usize, self.sample) > 0.,
            hover: self.pointer.hovered() == Some(target),
            pressed: self.pointer.pressed() == Some(target),
            disabled: !self.enabled(control),
            ..State::default()
        }
    }
    pub(super) fn button(&self, brush: &mut Brush, layout: &Layout, control: Control, label: &str) {
        Button::new(layout.rect(self, control), label)
            .radius(8)
            .focus_gap(0)
            .pointer_tint(self.pointer.amount(Target::Button(control), self.sample))
            .focus_amount(self.focus.amount(control as usize, self.sample))
            .paint(brush, self.state(control));
    }
    pub(super) fn property(&self, brush: &mut Brush, layout: &Layout, control: Control) {
        let value = self
            .copy_value(control)
            .unwrap_or_else(|| "Unavailable".into());
        let feedback = self.copied.for_row(control);
        layout
            .property(self.page, control, &value, self.renamed())
            .feedback(feedback)
            .paint(brush, self.state(control));
    }
    pub(super) fn segment(&self, brush: &mut Brush, layout: &Layout) {
        let focus = [Read, Write]
            .iter()
            .position(|&control| self.state(control).focus);
        Segmented::new(
            layout.segment_row(self),
            &["Read only", "Read and write"],
            usize::from(self.access == Access::ReadWrite),
        )
        .paint_feedback(brush, focus, |i| {
            self.pointer
                .amount(Target::Button([Read, Write][i]), self.sample)
        });
    }

    pub(super) fn heading(&self) -> &'static str {
        match self.page {
            Page::Checking => "Share on network",
            Page::Failure if self.failure == Some(Error::Setup) => "Sharing isn’t ready",
            Page::Failure => "Sharing unavailable",
            Page::Managed | Page::Legacy if self.creating() => "Share on network",
            Page::Managed | Page::Legacy => "Manage sharing",
            Page::Restricted => "Shared on network",
            Page::AddPerson => "Add person",
            Page::Transfer => "Manage in Files",
            Page::Setup => "Set up in NixOS",
            Page::Conflict => "Share still in use",
            Page::NameConflict => "Name already in use",
            Page::Ready => "Ready to share",
            Page::Stop | Page::Revoke => unreachable!(),
        }
    }

    pub(super) fn primary_label(&self) -> &'static str {
        if let Some(action) = &self.pending {
            return if matches!(action, Action::Inspect) {
                "Checking…"
            } else {
                "Saving…"
            };
        }
        match self.page {
            Page::NameConflict => "Go back",
            Page::Transfer => "Continue",
            Page::Ready => "Share folder",
            Page::AddPerson => "Add person",
            Page::Managed | Page::Legacy if self.creating() => "Share folder",
            Page::Managed | Page::Legacy => "Save changes",
            _ => "Check again",
        }
    }

    pub(super) fn extra_label(&self) -> Option<&'static str> {
        match self.page {
            Page::Ready => Some("Back"),
            Page::Conflict => Some("Setup steps"),
            Page::Managed | Page::Legacy | Page::Restricted if self.can_stop() => {
                Some("Stop sharing…")
            }
            _ => None,
        }
    }

    pub(super) fn paint_extra(&self, brush: &mut Brush, layout: &Layout) {
        match self.page {
            Page::Checking => {
                Modal::paint_body(brush, "Checking sharing settings…", layout.row(64, 40), 2);
            }
            Page::Failure => {
                let reason = match self.failure {
                    Some(Error::Setup) => {
                        self.property(brush, layout, Enable);
                        "Enable Samba and this option in NixOS, then rebuild and check again."
                    }
                    Some(error) => error.message(),
                    None => return,
                };
                Modal::paint_body(brush, reason, layout.row(116, 60), 3);
            }
            Page::NameConflict => {
                self.property(brush, layout, Address);
                Modal::paint_body(
                    brush,
                    "Another share uses this address. Go back and choose a different name. Files won’t replace it.",
                    layout.row(116, 40),
                    2,
                );
            }
            Page::Restricted => {
                self.property(brush, layout, Address);
                let reason = match self.share() {
                    Some(Share::Usershare(s)) if s.can_stop() => {
                        "This share uses custom settings. You can stop sharing here or edit the settings in Samba."
                    }
                    Some(Share::Usershare(s))
                        if s.origin == files_ops::devices::sharing::Origin::OtherUser =>
                    {
                        "Only the account that shared this folder can change access or stop sharing."
                    }
                    _ => "Files can’t safely change this share. Review its settings in Samba.",
                };
                Modal::paint_body(brush, reason, layout.row(116, 60), 3);
            }
            Page::AddPerson => {
                brush.label_left(
                    "Local account",
                    Modal::BODY,
                    layout.row(60, 36),
                    brush.theme.text1,
                );
                Dropdown::new(layout.rect(self, Account), self.accounts.len()).paint(
                    brush,
                    &self.accounts[self.account],
                    self.state(Account),
                );
                brush.label_left(
                    "Access",
                    Modal::BODY,
                    layout.row(112, 36),
                    brush.theme.text1,
                );
                self.segment(brush, layout);
                Modal::paint_body(
                    brush,
                    "Save changes to grant access. The account also needs a Samba password and local folder access.",
                    layout.row(164, 60),
                    3,
                );
            }
            _ => self.transfer_page(brush, layout),
        }
    }

    fn transfer_page(&self, brush: &mut Brush, layout: &Layout) {
        self.property(brush, layout, Address);
        brush.separator(layout.row(100, 1));
        let subtitle = match self.page {
            Page::Transfer => "Choose your access",
            Page::Ready => "Review access",
            Page::Setup => "Update your NixOS configuration",
            _ => "Check your NixOS configuration",
        };
        brush.label_left(
            subtitle,
            Style::new(14, 500),
            layout.row(116, 24),
            brush.theme.text1,
        );
        match self.page {
            Page::Transfer | Page::Ready => {
                self.person_row(brush, layout, 0);
                let (scope, detail) = if self.page == Page::Transfer {
                    (
                        "Only you will have access after setup. Existing Samba permissions won’t transfer.",
                        "You’ll need to rebuild NixOS once. Sharing will pause until you finish setup in Files.",
                    )
                } else {
                    (
                        "Only you will have access. Files will check the address again before sharing.",
                        "Requires administrator approval.",
                    )
                };
                Modal::paint_body(brush, scope, layout.row(192, 40), 2);
                Modal::paint_body(brush, detail, layout.row(244, 40), 2);
            }
            Page::Conflict => {
                Modal::paint_body(
                    brush,
                    "NixOS still manages this share. Remove its definition and rebuild before checking again.",
                    layout.row(152, 40),
                    2,
                );
                self.property(brush, layout, Remove);
            }
            _ => {
                self.property(brush, layout, Enable);
                self.property(brush, layout, Remove);
                Modal::paint_body(
                    brush,
                    "Rebuild NixOS, then check again. Sharing pauses until you finish here. Your files stay on disk.",
                    layout.row(244, 40),
                    2,
                );
            }
        }
    }
}
