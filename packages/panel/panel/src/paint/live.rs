use super::{Kind, Painter, Rect, Style, Widget};
use crate::live::{Popover, Tone};
use stilra_color::Rgba;
use stilra_ui::{
    Text, Theme,
    interact::Interact,
    widgets::{BUTTON, Button},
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

        let rect = widget.rect;
        let dot = Rect::new(rect.x + rect.width / 2 - 5, rect.y + 9, 10, 10);
        self.round(dot, 5, theme.on_rec, 0);

        let caption = Rect::new(rect.x, rect.y + 24, rect.width, 14);
        self.ui
            .label(text, "LIVE", Style::Date, caption, theme.on_rec);

        let size = 15;
        let badge = Rect::new(rect.x + rect.width - size - 3, rect.y + 2, size, size);
        self.round(badge, size / 2, theme.badge, 0);
        self.ui
            .label(text, &count.to_string(), Style::Date, badge, theme.ink);

        if open {
            self.round(rect, 16, theme.on_rec, 1);
        }
    }

    /// Sharing popover page inside `body`: rules, texts, then buttons.
    /// Self-contained: layout, pointer state and theme come from the caller.
    pub fn live_popover(
        &mut self,
        text: &mut Text,
        theme: &Theme,
        body: Rect,
        page: &Popover,
        pointer: &Interact,
    ) {
        let at = |rect: Rect| Rect::new(body.x + rect.x, body.y + rect.y, rect.width, rect.height);

        self.round(body, 18, theme.popover, 0);
        self.round(body, 18, theme.border, 1);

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
            let state = pointer.state(index);
            let button = Button::new(rect, &item.label).radius(8);
            let mut brush = self.brush(text, theme);

            button.backdrop(&mut brush, state);
            button.hover(&mut brush, state);

            if item.danger {
                let canvas = &mut *brush.painter;
                canvas.caption(brush.text, &item.label, BUTTON, rect, theme.danger);
            } else {
                button.caption(&mut brush, state);
            }
        }
    }

    /// Text starting at the left edge of `rect`, ellipsized to its width.
    fn left_text(&mut self, text: &mut Text, value: &str, style: Style, rect: Rect, color: Rgba) {
        let Some(label) = text.ellipsized(value, style, rect, self.scale) else {
            return;
        };

        let width = (label.width() + self.scale - 1) / self.scale;
        let shown = Rect::new(rect.x, rect.y, width, rect.height);

        label.draw(&mut self.ui.canvas, shown, color, self.scale);
    }
}
