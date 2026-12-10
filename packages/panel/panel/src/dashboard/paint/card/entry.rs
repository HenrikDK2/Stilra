use super::{CardHit, CardView, Content, Options, Painter, Rect, Style};
use crate::details::Prompt;
use stilra_ui::widgets::{DialogActions, Modal, TextField};

impl Painter<'_> {
    /// Password or reply field: masked password, typed reply or a placeholder.
    pub(super) fn entry(
        &mut self,
        content: &mut Content,
        rect: Rect,
        options: &Options,
        view: CardView,
    ) {
        let Some((prompt, typed)) = &options.reply else {
            return;
        };

        let theme = &content.config.theme;

        let mut brush = self.brush(&mut content.text, theme);

        if let Prompt::Bluetooth(_, kind) = prompt {
            self.pairing_entry(content, rect, *kind, typed, (options.reply_focused, view));
            return;
        }

        if matches!(prompt, Prompt::Password(_)) {
            let buttons = crate::drawer::entry_buttons(rect, true);
            TextField::authentication(rect, false)
                .reserve_right(rect.right() - buttons[0].x + Modal::BUTTON_GAP)
                .paint(&mut brush, typed, options.reply_focused);
            DialogActions::new("Connect")
                .enabled(!typed.is_empty())
                .pointer_tint(
                    [false, true].map(|submit| view.tint(CardHit::PasswordAnswer(submit))),
                )
                .paint_in(&mut brush, buttons);
        } else {
            TextField::new(rect)
                .rounded(10, 12)
                .style(Style::Row.into())
                .placeholder("Type a reply…")
                .paint(&mut brush, typed, options.reply_focused);
        }
    }

    fn pairing_entry(
        &mut self,
        content: &mut Content,
        rect: Rect,
        kind: panel_system::bluetooth::PairingPrompt,
        typed: &stilra_ui::TextEdit<stilra_app::text_field::Credential>,
        (focused, view): (bool, CardView),
    ) {
        use panel_system::bluetooth::PairingPrompt;

        let theme = &content.config.theme;

        let buttons =
            crate::drawer::entry_buttons(rect, !matches!(kind, PairingPrompt::DisplayPasskey(_)));
        let reserve = rect.right() - buttons[0].x + Modal::BUTTON_GAP;
        let label = Rect::new(
            rect.x + 12,
            rect.y,
            (rect.width - 12 - reserve).max(0),
            rect.height,
        );
        let mut brush = self.brush(&mut content.text, theme);

        match kind {
            PairingPrompt::Confirm(key) => {
                brush.label_left(
                    &format!("Confirm {key:06}"),
                    Style::Caption,
                    label,
                    theme.text1,
                );
            }
            PairingPrompt::DisplayPasskey(key) => {
                brush.label_left(
                    &format!("Type {key:06} on device"),
                    Style::Caption,
                    label,
                    theme.text1,
                );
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
}
