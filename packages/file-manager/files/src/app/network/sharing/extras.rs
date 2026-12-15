use super::*;
use stilra_app::ui::{
    Brush,
    interact::State,
    text::Style,
    widgets::{Button, Dropdown, Modal, Segmented},
};

impl Sharing {
    pub(super) fn state(&self, c: Control) -> State {
        let target = Target::Button(c);
        State {
            focus: self.focus.amount(c as usize, self.sample) > 0.,
            hover: self.pointer.hovered() == Some(target),
            pressed: self.pointer.pressed() == Some(target),
            disabled: !self.enabled(c),
            ..State::default()
        }
    }
    pub(super) fn button(&self, b: &mut Brush, l: &Layout, c: Control, label: &str) {
        Button::new(l.rect(self, c), label)
            .radius(8)
            .focus_gap(0)
            .pointer_tint(self.pointer.amount(Target::Button(c), self.sample))
            .focus_amount(self.focus.amount(c as usize, self.sample))
            .paint(b, self.state(c));
    }
    pub(super) fn property(&self, b: &mut Brush, l: &Layout, c: Control) {
        let value = self.copy_value(c).unwrap_or_else(|| "Unavailable".into());
        let feedback = self.copied.for_row(c);
        l.property(self.page, c, &value, self.renamed())
            .feedback(feedback)
            .paint(b, self.state(c));
    }
    pub(super) fn segment(&self, b: &mut Brush, l: &Layout) {
        let focus = [Read, Write].iter().position(|&c| self.state(c).focus);
        Segmented::new(
            l.segment_row(self),
            &["Read only", "Read and write"],
            usize::from(self.access == Access::ReadWrite),
        )
        .paint_feedback(b, focus, |i| {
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

    pub(super) fn paint_extra(&self, b: &mut Brush, l: &Layout) {
        match self.page {
            Page::Checking => {
                Modal::paint_body(b, "Checking sharing settings…", l.row(64, 40), 2);
            }
            Page::Failure => {
                let reason = match self.failure {
                    Some(Error::Setup) => {
                        self.property(b, l, Enable);
                        "Enable Samba and this option in NixOS, then rebuild and check again."
                    }
                    Some(error) => error.message(),
                    None => return,
                };
                Modal::paint_body(b, reason, l.row(116, 60), 3);
            }
            Page::NameConflict => {
                self.property(b, l, Address);
                Modal::paint_body(
                    b,
                    "Another share uses this address. Go back and choose a different name. Files won’t replace it.",
                    l.row(116, 40),
                    2,
                );
            }
            Page::Restricted => {
                self.property(b, l, Address);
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
                Modal::paint_body(b, reason, l.row(116, 60), 3);
            }
            Page::AddPerson => {
                b.label_left("Local account", Modal::BODY, l.row(60, 36), b.theme.text1);
                Dropdown::new(l.rect(self, Account), self.accounts.len()).paint(
                    b,
                    &self.accounts[self.account],
                    self.state(Account),
                );
                b.label_left("Access", Modal::BODY, l.row(112, 36), b.theme.text1);
                self.segment(b, l);
                Modal::paint_body(
                    b,
                    "Save changes to grant access. The account also needs a Samba password and local folder access.",
                    l.row(164, 60),
                    3,
                );
            }
            _ => self.transfer_page(b, l),
        }
    }

    fn transfer_page(&self, b: &mut Brush, l: &Layout) {
        self.property(b, l, Address);
        b.separator(l.row(100, 1));
        let subtitle = match self.page {
            Page::Transfer => "Choose your access",
            Page::Ready => "Review access",
            Page::Setup => "Update your NixOS configuration",
            _ => "Check your NixOS configuration",
        };
        b.label_left(subtitle, Style::new(14, 500), l.row(116, 24), b.theme.text1);
        match self.page {
            Page::Transfer | Page::Ready => {
                self.person_row(b, l, 0);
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
                Modal::paint_body(b, scope, l.row(192, 40), 2);
                Modal::paint_body(b, detail, l.row(244, 40), 2);
            }
            Page::Conflict => {
                Modal::paint_body(
                    b,
                    "NixOS still manages this share. Remove its definition and rebuild before checking again.",
                    l.row(152, 40),
                    2,
                );
                self.property(b, l, Remove);
            }
            _ => {
                self.property(b, l, Enable);
                self.property(b, l, Remove);
                Modal::paint_body(
                    b,
                    "Rebuild NixOS, then check again. Sharing pauses until you finish here. Your files stay on disk.",
                    l.row(244, 40),
                    2,
                );
            }
        }
    }
}
