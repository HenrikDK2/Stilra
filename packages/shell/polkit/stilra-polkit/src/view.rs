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
    let identity_label = &challenge.users[dialog.user];

    let detail_label = if dialog.details {
        &challenge.action
    } else {
        "Show action details"
    };
    let buttons = [
        (details, detail_label),
        (identity, identity_label.as_str()),
        (cancel, "Cancel"),
        (submit, "Authenticate"),
    ];

    for (index, (rect, label)) in buttons.into_iter().enumerate() {
        let selected = index == 3;
        let color = if selected { theme.accent } else { theme.card };
        let ink = if selected { theme.ink } else { theme.text1 };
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

    brush
        .painter
        .ring(layout.controls[dialog.focus], 10, 1, theme.focus);
}

fn paint_answer(dialog: &Dialog, brush: &mut Brush, answer: Rect) {
    let theme = brush.theme;

    if let Some((prompt, visible)) = &dialog.prompt {
        brush.painter.label_ellipsized(
            brush.text,
            prompt,
            Style::new(14, 500),
            answer.offset(0, -34),
            theme.text1,
        );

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
