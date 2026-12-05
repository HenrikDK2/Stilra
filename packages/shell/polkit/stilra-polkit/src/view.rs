use super::dialog::{Dialog, NoticeKind};
use stilra_app::Size;
use stilra_ui::{Brush, Rect, interact::State, text::Style, widgets::PasswordField};

const WIDTH: i32 = 384;
const UNIT: i32 = 4;
const PAD: i32 = 5 * UNIT;
const GAP: i32 = 2 * UNIT;
const CONTROL_HEIGHT: i32 = 9 * UNIT;
const CAPTION_HEIGHT: i32 = 6 * UNIT;

pub fn bounds(size: Size) -> Rect {
    let width = (size.width as i32 - 16).clamp(0, WIDTH);
    Rect::new(
        (size.width as i32 - width) / 2,
        0,
        width,
        size.height as i32,
    )
}

#[derive(Clone, Copy, Default)]
pub struct Layout {
    pub controls: [Rect; 5],
}

impl Layout {
    pub fn options(&self, selected: usize, count: usize) -> impl Iterator<Item = (usize, Rect)> {
        let first = selected / 4 * 4;
        (first..count.min(first + 4))
            .enumerate()
            .map(|(slot, index)| (index, self.controls[1].offset(0, 24 * (slot as i32 + 1))))
    }
}

fn custom_prompt(dialog: &Dialog) -> Option<&str> {
    let (prompt, visible) = dialog.prompt.as_ref()?;
    (*visible
        || !prompt
            .trim()
            .trim_end_matches(':')
            .trim_end()
            .eq_ignore_ascii_case("password"))
    .then_some(prompt)
}

pub fn paint(dialog: &Dialog, brush: &mut Brush, size: Size) -> Layout {
    let area = bounds(size);
    let width = (area.width - PAD * 2).max(0);
    let title_width = (width - 30).max(1);
    let theme = brush.theme;
    let challenge = &dialog.request.challenge;
    let title_style = Style::new(17, 600);
    let lines = brush
        .text
        .wrap(&challenge.message, title_style, title_width, 2)
        .to_vec();
    let title_height = lines.len().max(1) as i32 * 22;
    let prompt = custom_prompt(dialog);

    let notice = if dialog.notice.is_empty() && dialog.retry {
        "Authentication failed. Try again."
    } else {
        &dialog.notice
    };

    let detail_rows = if dialog.details {
        1 + challenge.details.len()
    } else {
        0
    };
    let detail_height =
        (detail_rows.min(usize::try_from((area.height - 230).max(20) / 20).unwrap_or(1)) as i32)
            * 20;
    let identity_y = PAD + title_height + detail_height + GAP;
    let field_y = identity_y + CAPTION_HEIGHT + GAP + i32::from(prompt.is_some()) * 20;
    let buttons_y =
        field_y + CONTROL_HEIGHT + PAD + i32::from(!notice.is_empty()) * (GAP + CAPTION_HEIGHT);
    let height = buttons_y + CONTROL_HEIGHT + PAD;
    let card = Rect::new(area.x, (area.height - height) / 2, area.width, height);
    let row = |y, h| Rect::new(card.x + PAD, card.y + y, width, h);
    brush.painter.fill(card, 14, theme.popover);
    brush.painter.ring(card, 14, 1, theme.border);

    let info = paint_title(brush, card, &lines);

    for (index, line) in std::iter::once(&challenge.action)
        .chain(&challenge.details)
        .take((detail_height / 20) as usize)
        .enumerate()
    {
        brush.painter.label_left(
            brush.text,
            line,
            Style::new(12, 400),
            row(PAD + title_height + index as i32 * 20, 20),
            theme.text2,
        );
    }

    let identity = row(identity_y, CAPTION_HEIGHT);
    paint_identity(dialog, brush, identity);
    let answer = row(field_y, CONTROL_HEIGHT);

    if let Some(label) = prompt {
        brush.painter.label_left(
            brush.text,
            label,
            Style::new(13, 500),
            row(field_y - 20, 20),
            theme.text1,
        );
    }

    paint_answer(dialog, brush, answer);

    if !notice.is_empty() {
        let color = if dialog.retry || dialog.notice_kind == NoticeKind::Error {
            theme.danger
        } else {
            theme.text2
        };
        brush.painter.label_left(
            brush.text,
            notice,
            Style::new(13, 400),
            row(field_y + CONTROL_HEIGHT + GAP, CAPTION_HEIGHT),
            color,
        );
    }

    let [cancel, submit] = paint_buttons(dialog, brush, row(buttons_y, CONTROL_HEIGHT));
    let layout = Layout {
        controls: [info, identity, answer, cancel, submit],
    };

    paint_picker(dialog, brush, &layout);

    if dialog.focus != 2 {
        brush
            .painter
            .ring(layout.controls[dialog.focus], 8, 1, theme.focus);
    }

    layout
}

fn paint_buttons(dialog: &Dialog, brush: &mut Brush, row: Rect) -> [Rect; 2] {
    let theme = brush.theme;
    let active = dialog.can_submit();
    let style = Style::new(14, 550);
    let mut button_width = |label| brush.text.measure(label, style) + 8 * UNIT;
    let cancel = Rect::new(row.x, row.y, button_width("Cancel"), row.height);
    let width = button_width("Authenticate");
    let submit = Rect::new(row.right() - width, row.y, width, row.height);

    for (rect, label, fill, ink) in [
        (cancel, "Cancel", theme.card, theme.text1),
        (
            submit,
            "Authenticate",
            if active { theme.accent } else { theme.card },
            if active { theme.ink } else { theme.text3 },
        ),
    ] {
        brush.painter.fill(rect, 8, fill);

        if rect == submit && !active {
            brush.painter.ring(rect, 8, 1, theme.border);
        }

        brush
            .painter
            .label_ellipsized(brush.text, label, style, rect, ink);
    }

    [cancel, submit]
}

fn paint_answer(dialog: &Dialog, brush: &mut Brush, answer: Rect) {
    let theme = brush.theme;

    if let Some((_, visible)) = &dialog.prompt {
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
                .paint(brush, State::default());
        }

        if dialog.focus == 2 {
            brush.painter.ring(answer, 10, 2, theme.focus);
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

fn paint_title(brush: &mut Brush, card: Rect, lines: &[String]) -> Rect {
    let theme = brush.theme;

    for (index, line) in lines.iter().enumerate() {
        let title = Rect::new(
            card.x + PAD,
            card.y + PAD + index as i32 * 22,
            (card.width - 2 * PAD - 30).max(1),
            22,
        );
        brush
            .painter
            .label_left(brush.text, line, Style::new(17, 600), title, theme.text1);
    }

    let info = Rect::new(card.right() - PAD - 24, card.y + PAD, 24, 24);
    brush.painter.ring(info.inset(4), 8, 1, theme.text3);
    brush
        .painter
        .label_ellipsized(brush.text, "i", Style::new(12, 600), info, theme.text2);

    info
}

fn paint_identity(dialog: &Dialog, brush: &mut Brush, identity: Rect) {
    let theme = brush.theme;
    let challenge = &dialog.request.challenge;

    let arrow = if challenge.users.len() > 1 {
        " ▾"
    } else {
        ""
    };
    let name = format!("as {}{arrow}", challenge.users[dialog.user].display);
    brush.painter.label_left(
        brush.text,
        &name,
        Style::new(14, 400),
        identity,
        theme.text2,
    );
}
