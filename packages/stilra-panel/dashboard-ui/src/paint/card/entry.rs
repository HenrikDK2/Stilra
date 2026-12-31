use super::{CardHit, CardView, Options, Painter, Rect, Style};
use panel_dashboard::details::Prompt;
use stilra_ui::widgets::{DialogActions, Modal, TextField};

/// Password or reply field: masked password, typed reply or a placeholder.
pub(super) fn entry<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    rect: Rect,
    options: &Options,
    view: CardView,
) {
    let Some((prompt, typed)) = &options.reply else {
        return;
    };

    let theme = content.theme;

    let mut brush = painter.widgets(content.text, theme);

    if let Prompt::Bluetooth(_, kind) = prompt {
        let field = PairingField {
            kind: *kind,
            typed,
            focused: options.reply_focused,
        };
        pairing_entry(painter, content, rect, field, view);
        return;
    }

    if matches!(prompt, Prompt::Password(_)) {
        let buttons = panel_dashboard::drawer::entry_buttons(rect, true);
        TextField::authentication(rect, false)
            .reserve_right(rect.right() - buttons[0].x + Modal::BUTTON_GAP)
            .paint(&mut brush, typed, options.reply_focused);
        DialogActions::new("Connect")
            .enabled(!typed.is_empty())
            .pointer_tint([false, true].map(|submit| view.tint(CardHit::PasswordAnswer(submit))))
            .paint_in(&mut brush, buttons);
    } else {
        TextField::new(rect)
            .rounded(10, 12)
            .style(Style::Row.into())
            .placeholder("Type a reply…")
            .paint(&mut brush, typed, options.reply_focused);
    }
}

/// The Bluetooth pairing prompt and what has been typed into it.
struct PairingField<'a> {
    kind: panel_system::bluetooth::PairingPrompt,
    typed: &'a stilra_ui::TextEdit<stilra_app::text_field::Credential>,
    focused: bool,
}

fn pairing_entry<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    rect: Rect,
    field: PairingField<'_>,
    view: CardView,
) {
    use panel_system::bluetooth::PairingPrompt;

    let PairingField {
        kind,
        typed,
        focused,
    } = field;

    let theme = content.theme;

    let buttons = panel_dashboard::drawer::entry_buttons(
        rect,
        !matches!(kind, PairingPrompt::DisplayPasskey(_)),
    );
    let reserve = rect.right() - buttons[0].x + Modal::BUTTON_GAP;
    let label = Rect::new(
        rect.x + 12,
        rect.y,
        (rect.width - 12 - reserve).max(0),
        rect.height,
    );
    let mut brush = painter.widgets(content.text, theme);

    match kind {
        PairingPrompt::Confirm(key) => {
            let mut buf = stilra_os_api::StackBuf::<32>::new();
            buf.fmt(format_args!("Confirm {key:06}"));
            brush.label_left(&buf, Style::Caption, label, theme.text1);
        }
        PairingPrompt::DisplayPasskey(key) => {
            let mut buf = stilra_os_api::StackBuf::<32>::new();
            buf.fmt(format_args!("Type {key:06} on device"));
            brush.label_left(&buf, Style::Caption, label, theme.text1);
        }
        PairingPrompt::Pin | PairingPrompt::Passkey => {
            let placeholder = if matches!(kind, PairingPrompt::Pin) {
                "Enter PIN"
            } else {
                "Enter passkey"
            };
            TextField::new(rect)
                .rounded(10, 12)
                .reserve_right(reserve)
                .style(Style::Caption.into())
                .placeholder(placeholder)
                .paint(&mut brush, typed, focused);
        }
    }

    DialogActions::new("OK")
        .pointer_tint([false, true].map(|accept| view.tint(CardHit::PairingAnswer(accept))))
        .paint_in(&mut brush, buttons);
}
