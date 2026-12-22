use crate::rail::widgets::{Kind, Widget};
use crate::{
    Content,
    dashboard::live::{Action, Capture, Tone},
};
use stilra_ui::{Painter, Rect};

use stilra_raster::IconKind;
use stilra_ui::{
    Text, Theme,
    interact::State,
    text::Style,
    widgets::{Badge, Button, IconDisc, StatusChip, Tooltip},
};

/// LIVE chip: recording dot, "LIVE", session count badge, ring while the popover is open.
/// Draws nothing for other widgets. Self-contained: only parameters and theme tokens.
pub(crate) fn live_chip(
    painter: &mut Painter,
    text: &mut Text,
    theme: &Theme,
    widget: &Widget,
    open: bool,
) {
    let Kind::Live(count) = widget.kind else {
        return;
    };

    StatusChip::new(widget.rect, "LIVE", count)
        .expanded(open)
        .paint(&mut painter.widgets(text, theme));
}

/// Sharing popover page inside `body`.
pub fn live_popover(
    painter: &mut Painter,
    content: &mut Content,
    (glass, body): (Rect, Rect),
    capture: &mut Capture,
    sample: u64,
) {
    let (feedback, focus, tip) = (capture.pointer, capture.focus, capture.tip_line);
    let page = capture.popover();
    let text = &mut content.text;
    let theme = &content.config.theme;
    let at = |rect: Rect| Rect::new(body.x + rect.x, body.y + rect.y, rect.width, rect.height);

    painter.widgets(text, theme).shadowed_panel_glass(
        glass,
        12,
        crate::dashboard::drawer::POPOVER_SHADOW,
        theme.panel_detail(),
    );
    painter.set_clip(painter.clip().intersection(glass.inset(2)));

    let mut brush = painter.widgets(text, theme);

    for rule in &page.rules {
        brush.separator(at(*rule));
    }

    for line in &page.lines {
        let (style, color) = match line.tone {
            Tone::Primary => (Style::new(15, 400), theme.text1),
            Tone::Secondary => (Style::new(12, 400), theme.text2),
        };

        let rect = at(line.rect);

        if line.text == "Sharing" {
            let badge = Rect::new(body.x + 16, rect.y - 4, 32, 32);
            IconDisc::blank(badge).paint(&mut painter.widgets(text, theme));
            Badge::dot(painter, badge.place(10, 10, 0.5, 0.5), theme.danger);
        }

        painter
            .widgets(text, theme)
            .label_left(&line.text, style, rect, color);
    }

    for (index, item) in page.buttons.iter().enumerate() {
        let rect = at(item.rect);
        let state = State {
            focus: focus == Some(index),
            ..State::default()
        };

        let tint = feedback.amount(index, sample);
        let mut brush = painter.widgets(text, theme);

        if item.action == Action::Back {
            Button::icon(rect, IconKind::ChevronLeft, 195)
                .pointer_tint(tint)
                .paint(&mut brush, state);
            continue;
        }

        if item.action == Action::OpenSaved {
            Button::disclosure(rect, &item.label, 196)
                .pointer_tint(tint)
                .paint(&mut brush, state);
            continue;
        }

        Button::new(rect, &item.label)
            .kind(stilra_ui::widgets::Kind::Plain)
            .radius(8)
            .danger_ink(item.danger)
            .pointer_tint(tint)
            .paint(&mut brush, state);
    }

    let line = tip.and_then(|index| page.lines.get(index)).or_else(|| {
        let button = page.buttons.get(focus?)?;
        page.lines.iter().find(|line| {
            (line.rect.y - button.rect.y).abs() <= 2 && line.rect.right() <= button.rect.x
        })
    });

    if glass == body
        && let Some(line) = line
    {
        let style = match line.tone {
            Tone::Primary => Style::new(15, 400),
            Tone::Secondary => Style::new(12, 400),
        };

        Tooltip::new(&line.text).style(style).overflow_name(
            &mut painter.widgets(text, theme),
            at(line.rect),
            body.inset(6),
        );
    }
}
