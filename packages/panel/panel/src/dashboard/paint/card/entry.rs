use super::{CardHit, CardView, Content, Options, Painter, Rect, State, Style};
use crate::details::Prompt;
use stilra_ui::widgets::{Button, TextField};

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
            TextField::authentication(rect, false)
                .reserve_right(128)
                .paint(&mut brush, typed, options.reply_focused);
            for (index, (rect, label)) in crate::drawer::password_buttons(rect)
                .into_iter()
                .zip(["Cancel", "Connect"])
                .enumerate()
            {
                let submit = index == 1;
                Button::inline(rect, label, Style::Caption)
                    .pointer_tint(view.tint(CardHit::PasswordAnswer(submit)))
                    .paint(
                        &mut brush,
                        State {
                            disabled: submit && typed.is_empty(),
                            ..State::default()
                        },
                    );
            }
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

        let label = Rect::new(rect.x + 12, rect.y, rect.width - 108, rect.height);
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
                    .reserve_right(96)
                    .style(Style::Caption.into())
                    .placeholder(placeholder)
                    .paint(&mut brush, typed, focused);
            }
        }

        for (index, text) in ["OK", "Cancel"].into_iter().enumerate() {
            if index == 0 && matches!(kind, PairingPrompt::DisplayPasskey(_)) {
                continue;
            }

            let button = Rect::new(
                rect.x + rect.width - 96 + index as i32 * 48,
                rect.y + 3,
                44,
                rect.height - 6,
            );
            Button::inline(button, text, Style::Caption)
                .pointer_tint(view.tint(CardHit::PairingAnswer(index == 0)))
                .paint(&mut brush, State::default());
        }
    }
}
