use stilra_app::ui::{
    Brush, IconKind, Rect,
    interact::State,
    widgets::{Button, DialogHeading, FormNotice, LabeledInput, Modal, TextField},
};

use super::{Dialog, Focus, Target, fields, layout::Geometry};

impl Dialog {
    pub(super) fn connect(now: u64) -> Self {
        let mut dialog = Self::new();
        dialog.phase = super::Phase::Direct;
        dialog.enter_manual(now);
        dialog
    }
}

pub(super) fn height() -> i32 {
    232
}

pub(super) fn paint(brush: &mut Brush, geometry: &Geometry, dialog: &Dialog) {
    let title = geometry.modal.title();
    if dialog.phase == super::Phase::Direct {
        DialogHeading::new(IconKind::Ethernet, "Connect to SMB", "")
            .paint(brush, Rect::new(title.x, title.y, title.width, 36));
    } else {
        let back = geometry.back;
        Button::glyph(back, IconKind::ChevronLeft, 0, 18)
            .radius(8)
            .focus_gap(0)
            .focus_amount(dialog.focus.amount(Focus::Location as usize, dialog.sample))
            .pointer_tint(dialog.pointer.amount(Target::Parent, dialog.sample))
            .paint(brush, State::default());
        let left = back.right() + 4;
        brush.label_left(
            "Enter address",
            Modal::TITLE,
            Rect::new(left, title.y, title.right() - left, back.height),
            brush.theme.text1,
        );
    }

    let row = geometry.address;
    let field = LabeledInput::new(row, fields::label(Focus::Address));
    let feedback = notice(dialog);
    field.paint_label(brush);
    TextField::new(field.input())
        .placeholder("smb://server/share")
        .error(matches!(feedback, FormNotice::Error(_)))
        .paint(brush, &dialog.address, dialog.focus() == Focus::Address);
    feedback.paint(
        brush,
        Rect::new(row.x, row.bottom() + 8, row.width, Modal::BODY_LINE),
    );
}

fn notice(dialog: &Dialog) -> FormNotice<'static> {
    if let Some(location) = dialog.chosen() {
        return FormNotice::Info(if location.is_share() {
            "Connect directly to this shared folder."
        } else if location.is_discovery() || location.uri() == "smb:///" {
            "Browse available servers."
        } else {
            "Browse this server’s shared folders."
        });
    }

    let value = dialog.address.value();
    if value.is_empty() && !dialog.rejected_credentials {
        return FormNotice::Info("Use a server name, IP address or SMB path.");
    }

    FormNotice::Error(if value.is_empty() || value.contains('@') {
        "Enter the address without credentials. Sign in when prompted."
    } else if value.trim().starts_with("smb:///") {
        "Enter a server name between smb:// and the folder."
    } else {
        "Use smb://server or smb://server/share."
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_feedback_follows_the_typed_destination_and_recovers_after_correction() {
        let mut dialog = Dialog::new();
        dialog.manual = true;
        dialog.error = Some("Previous discovery failed".into());
        assert!(matches!(notice(&dialog), FormNotice::Info(_)));
        dialog.rejected_credentials = true;
        assert!(
            matches!(notice(&dialog), FormNotice::Error(message) if message.contains("credentials"))
        );
        dialog.set_address("smb:///Projects");
        assert!(
            matches!(notice(&dialog), FormNotice::Error(message) if message.contains("server name"))
        );
        dialog.set_address("smb://studio.local");
        assert!(
            matches!(notice(&dialog), FormNotice::Info(message) if message.starts_with("Browse this server"))
        );
        dialog.set_address("smb://studio.local/Projects");
        assert!(
            matches!(notice(&dialog), FormNotice::Info(message) if message.starts_with("Connect directly"))
        );
    }
}
