use super::{Kind, Painter, Rect, Style, Widget};
use crate::live::{Popover, Tone};
use stilra_color::Rgba;
use stilra_ui::{
    Text, Theme,
    interact::{PointerFeedback, State},
    widgets::{Button, StatusChip},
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

    /// Sharing popover page inside `body`: rules, texts, then buttons.
    /// Self-contained: layout, pointer state and theme come from the caller.
    pub fn live_popover(
        &mut self,
        text: &mut Text,
        theme: &Theme,
        body: Rect,
        page: &Popover,
        (pointer, sample): (&PointerFeedback<usize>, u64),
    ) {
        let at = |rect: Rect| Rect::new(body.x + rect.x, body.y + rect.y, rect.width, rect.height);

        self.brush(text, theme).popover(body, 0, true);

        for rule in &page.rules {
            self.round(at(*rule), 0, theme.separator, 0);
        }

        for line in &page.lines {
            let (style, color) = match line.tone {
                Tone::Primary => (Style::Workspace, theme.text1),
                Tone::Secondary => (Style::Mode, theme.text2),
            };

            self.left_text(text, &line.text, style, at(line.rect), color);
        }

        for (index, item) in page.buttons.iter().enumerate() {
            let rect = at(item.rect);
            Button::new(rect, &item.label)
                .radius(8)
                .danger_ink(item.danger)
                .pointer_tint(pointer.amount(index, sample))
                .paint(&mut self.brush(text, theme), State::default());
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
