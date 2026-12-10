use super::{Kind, Painter, Rect, Widget};
use crate::{
    Content,
    live::{Action, Capture, Tone},
};

use stilra_color::Rgba;
use stilra_raster::IconKind;
use stilra_ui::{
    Text, Theme,
    interact::State,
    text::Style,
    widgets::{Badge, Button, IconDisc, StatusChip, Tooltip},
};

impl Painter<'_> {
    /// LIVE chip: recording dot, "LIVE", session count badge, ring while the popover is open.
    /// Draws nothing for other widgets. Self-contained: only parameters and theme tokens.
    pub(super) fn live_chip(
        &mut self,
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
            .paint(&mut self.brush(text, theme));
    }

    /// Sharing popover page inside `body`.
    pub fn live_popover(
        &mut self,
        content: &mut Content,
        (glass, body): (Rect, Rect),
        capture: &mut Capture,
        sample: u64,
    ) {
        let (pointer, focus, tip) = (capture.pointer, capture.focus, capture.tip_line);
        let page = capture.popover();
        let text = &mut content.text;
        let theme = &content.config.theme;
        let at = |rect: Rect| Rect::new(body.x + rect.x, body.y + rect.y, rect.width, rect.height);

        self.brush(text, theme).shadowed_panel_glass(
            glass,
            12,
            crate::drawer::POPOVER_SHADOW,
            theme.glass.lerp(theme.text2, 0.13),
        );
        self.clip_to(glass.inset(2));

        let mut brush = self.brush(text, theme);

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
                IconDisc::blank(badge).paint(&mut self.brush(text, theme));
                Badge::dot(&mut self.ui, badge.place(10, 10, 0.5, 0.5), theme.danger);
            }

            self.left_text(text, &line.text, style, rect, color);
        }

        for (index, item) in page.buttons.iter().enumerate() {
            let rect = at(item.rect);
            let state = State {
                focus: focus == Some(index),
                ..State::default()
            };

            let tint = pointer.amount(index, sample);
            let mut brush = self.brush(text, theme);

            if item.action == Action::Back {
                Button::icon(rect, IconKind::ChevronLeft, 195)
                    .pointer_tint(tint)
                    .paint(&mut brush, state);
                continue;
            }

            if item.action == Action::OpenSaved {
                Button::flat_tile(rect)
                    .pointer_tint(tint)
                    .paint(&mut brush, state);
                brush.label_left(&item.label, Style::new(13, 400), rect.inset(4), theme.text2);
                brush.painter.glyph(
                    196,
                    IconKind::ChevronRight,
                    rect.place(20, 20, 1., 0.5),
                    14,
                    theme.text2,
                );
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
                &mut self.brush(text, theme),
                at(line.rect),
                body.inset(6),
            );
        }
    }

    /// Text starting at the left edge of `rect`, ellipsized to its width.
    fn left_text(&mut self, text: &mut Text, value: &str, style: Style, rect: Rect, color: Rgba) {
        let Some(label) = text.ellipsized(value, style, rect, self.scale) else {
            return;
        };

        let width = self.scale.logical_ceil(label.width());
        let shown = Rect::new(rect.x, rect.y, width, rect.height);

        label.draw(&mut self.ui.canvas, shown, color, self.scale);
    }
}
