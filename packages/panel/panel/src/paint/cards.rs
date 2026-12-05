use super::{Painter, Rect, Style};
use stilra_ui::{Text, Theme};

/// What a notification card shows; the caller extracts it from service state.
pub struct Card<'a> {
    pub summary: &'a str,
    pub body: &'a str,
    pub can_reply: bool,
}

impl Painter<'_> {
    /// Adapter: draws the open history entry from panel service state.
    pub(super) fn open_notification(&mut self, content: &mut crate::Content, rect: Rect) {
        let open = content
            .services
            .media
            .notifications()
            .history()
            .iter()
            .find(|entry| entry.open);
        let card = open.map(|entry| Card {
            summary: &entry.summary,
            body: &entry.body,
            can_reply: entry
                .actions
                .iter()
                .any(|action| action.key == "inline-reply"),
        });
        self.notifications(&mut content.text, &content.config.theme, rect, card);
    }

    /// Notification card: header, summary, body and Reply / Mark read buttons.
    /// Self-contained: only parameters and theme tokens.
    pub(super) fn notifications(
        &mut self,
        text: &mut Text,
        theme: &Theme,
        card: Rect,
        entry: Option<Card>,
    ) {
        let band = |row: i32| {
            Rect::new(
                card.x + 8,
                card.y + row * card.height / 4,
                card.width - 16,
                card.height / 4,
            )
        };

        for (row, value) in [
            "Notifications",
            entry
                .as_ref()
                .map_or("No notifications", |entry| entry.summary),
            entry.as_ref().map_or("", |entry| entry.body),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = band(row as i32);

            if let Some(label) = text.ellipsized(value, Style::Workspace, rect, self.scale) {
                label.draw(
                    &mut self.ui.canvas,
                    rect,
                    if row == 2 { theme.text2 } else { theme.text1 },
                    self.scale,
                );
            }
        }

        let Some(entry) = entry else { return };

        for (i, rect) in crate::drawer::notification_buttons(card)
            .into_iter()
            .enumerate()
        {
            if i == 0 && !entry.can_reply {
                continue;
            }

            let (title, fill, ink) = if i == 0 {
                ("Reply", theme.accent, theme.ink)
            } else {
                ("Mark read", theme.card, theme.text1)
            };
            self.round(rect, 8, fill, 0);

            if let Some(label) = text.label(title, Style::Workspace, rect.height, self.scale) {
                label.draw(&mut self.ui.canvas, rect, ink, self.scale);
            }
        }
    }
}
