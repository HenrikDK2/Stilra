use super::dialog::Dialog;
use stilra_app::Size;
use stilra_ui::{Brush, Rect, interact::State, text::Style, widgets::PasswordField};

pub fn bounds(size: Size) -> Rect {
    let width = (size.width as i32 - 24).clamp(0, 480);
    let height = (size.height as i32 - 16).clamp(0, 390);

    Rect::new(
        (size.width as i32 - width) / 2,
        (size.height as i32 - height) / 2,
        width,
        height,
    )
}

pub struct Layout {
    card: Rect,
    pub controls: [Rect; 5],
}

impl Layout {
    pub fn options(&self, selected: usize, count: usize) -> impl Iterator<Item = (usize, Rect)> {
        let first = selected / 4 * 4;
        (first..count.min(first + 4))
            .enumerate()
            .map(|(slot, index)| (index, self.controls[1].offset(0, 34 * (slot as i32 + 1))))
    }

    pub fn new(size: Size) -> Self {
        let card = bounds(size);
        let x = card.x + 24;
        let width = (card.width - 48).max(0);
        let row = |y| Rect::new(x, card.y + y, width, 32);
        let half = (width - 12) / 2;

        Self {
            card,
            controls: [
                row(70),
                row(140),
                row(220),
                Rect::new(x, card.bottom() - 56, half, 36),
                Rect::new(x + half + 12, card.bottom() - 56, half, 36),
            ],
        }
    }
}

pub fn paint(dialog: &Dialog, brush: &mut Brush, layout: &Layout) {
    let card = layout.card;
    let theme = brush.theme;
    brush.painter.fill(card, 18, theme.popover);
    brush.painter.ring(card, 18, 1, theme.border);
    let challenge = &dialog.request.challenge;
    let title = Rect::new(card.x + 24, card.y + 14, card.width - 48, 50);
    brush.painter.label_ellipsized(
        brush.text,
        &challenge.message,
        Style::new(19, 600),
        title,
        theme.text1,
    );
    let [details, identity, answer, cancel, submit] = layout.controls;

    let detail_label = if dialog.details {
        &challenge.action
    } else {
        "›  Show action details"
    };
    brush.painter.label_left(
        brush.text,
        detail_label,
        Style::new(14, 500),
        details,
        theme.text2,
    );
    paint_identity(dialog, brush, identity);
    let buttons = [(cancel, "Cancel"), (submit, "Authenticate")];

    for (rect, label) in buttons {
        let active = rect == submit && dialog.can_submit();
        let color = if active { theme.accent } else { theme.card };

        let ink = if active {
            theme.ink
        } else if rect == cancel {
            theme.text1
        } else {
            theme.text3
        };
        brush.painter.fill(rect, 10, color);
        brush
            .painter
            .label_ellipsized(brush.text, label, Style::new(14, 550), rect.inset(4), ink);
    }

    if dialog.details {
        let line = challenge.details.join(" · ");
        brush.painter.label_ellipsized(
            brush.text,
            &line,
            Style::new(12, 400),
            details.offset(0, 32),
            theme.text2,
        );
    }

    paint_answer(dialog, brush, answer);

    brush.painter.label_ellipsized(
        brush.text,
        &dialog.notice,
        Style::new(13, 400),
        answer.offset(0, 34),
        theme.text2,
    );

    if dialog.retry {
        brush.painter.label_ellipsized(
            brush.text,
            "Authentication failed. Try again.",
            Style::new(13, 500),
            answer.offset(0, 64),
            theme.danger,
        );
    }

    paint_picker(dialog, brush, layout);

    brush
        .painter
        .ring(layout.controls[dialog.focus], 10, 1, theme.focus);
}

fn paint_identity(dialog: &Dialog, brush: &mut Brush, row: Rect) {
    let accounts = &dialog.request.challenge.users;
    let account = &accounts[dialog.user];
    let theme = brush.theme;
    let avatar = Rect::new(row.x, row.y, row.height, row.height);
    brush.painter.fill(avatar, row.height / 2, theme.card);
    let initial: String = account
        .display
        .chars()
        .take(1)
        .flat_map(char::to_uppercase)
        .collect();
    brush.painter.label_ellipsized(
        brush.text,
        &initial,
        Style::new(16, 600),
        avatar,
        theme.accent_text,
    );
    let name = Rect::new(row.x + 44, row.y, row.width - 80, row.height);
    brush.painter.label_left(
        brush.text,
        &account.display,
        Style::new(16, 550),
        name,
        theme.text1,
    );

    if accounts.len() > 1 {
        let arrow = Rect::new(row.right() - 32, row.y, 32, row.height);

        let glyph = if dialog.picker.is_some() {
            "›"
        } else {
            "⌄"
        };
        brush
            .painter
            .label_ellipsized(brush.text, glyph, Style::new(16, 550), arrow, theme.text2);
    }
}

fn paint_answer(dialog: &Dialog, brush: &mut Brush, answer: Rect) {
    let theme = brush.theme;

    if let Some((prompt, visible)) = &dialog.prompt {
        if *visible
            || !prompt
                .trim()
                .trim_end_matches(':')
                .trim_end()
                .eq_ignore_ascii_case("password")
        {
            brush.painter.label_ellipsized(
                brush.text,
                prompt,
                Style::new(14, 500),
                answer.offset(0, -34),
                theme.text1,
            );
        }

        if *visible {
            brush.painter.fill(answer, 10, theme.card);
            let scale = brush.painter.scale();
            let text = dialog.answer.text();
            // The field's tail fits even for wide glyphs. Never cache a visible PAM reply.
            let count = (answer.width.saturating_sub(12) / 20).max(0) as usize;
            let start = text
                .char_indices()
                .rev()
                .take(count)
                .last()
                .map_or(text.len(), |(i, _)| i);
            if let Some(label) = brush.text.transient_label(
                &text[start..],
                Style::new(16, 500),
                answer.height,
                scale,
            ) {
                label.draw(&mut brush.painter.canvas, answer, theme.text1, scale);
            }
        } else {
            PasswordField::new(answer, dialog.answer.text().chars().count())
                .error(dialog.retry)
                .paint(
                    brush,
                    State {
                        focus: dialog.focus == 2,
                        ..Default::default()
                    },
                );
        }
    }
}

fn paint_picker(dialog: &Dialog, brush: &mut Brush, layout: &Layout) {
    let theme = brush.theme;
    let challenge = &dialog.request.challenge;

    if let Some(selected) = dialog.picker {
        for (index, option) in layout.options(selected, challenge.users.len()) {
            let name = &challenge.users[index].display;
            brush.painter.fill(option, 8, theme.card);

            if selected == index {
                brush.painter.ring(option, 8, 1, theme.focus);
            }

            brush.painter.label_left(
                brush.text,
                name,
                Style::new(15, 550),
                option.offset(8, 0),
                theme.text1,
            );
        }
    }
}
