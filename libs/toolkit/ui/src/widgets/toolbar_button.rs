use crate::{IconKind, Rect, Rgba, interact::State, text::Style};

use super::{Brush, Button};

const CAPTION: Style = Style::new(12, 550);

/// Flat toolbar actions with matching icon, caption and square split segment.
/// ```
/// use stilra_ui::{IconKind, Rect, widgets::ToolbarButton};
/// let save = ToolbarButton::new(Rect::new(0, 0, 108, 32), IconKind::Save)
///     .label("Save").split();
/// assert_eq!(save.parts().1.unwrap().width, 32);
/// ```
pub struct ToolbarButton<'a> {
    area: Rect,
    icon: IconKind,
    label: &'a str,
    split: bool,
}

impl<'a> ToolbarButton<'a> {
    /// Paint a regular-weight toolbar action, using a subdued fill for the primary action.
    pub fn paint_label(brush: &mut Brush, area: Rect, label: &str, primary: bool, state: State) {
        let theme = brush.theme;

        let (fill, ink) = match (primary, state.disabled, state.selected) {
            (_, true, _) => (theme.off, theme.text3),
            (true, _, _) => (theme.soft, theme.accent_text),
            (false, _, true) => (theme.hover, theme.text1),
            _ => (theme.card, theme.text1),
        };

        brush.painter.fill(area, 10, fill);

        if (state.hover || state.pressed) && !state.disabled {
            brush.painter.hover(area, 10, theme);
        }

        if state.focus {
            brush.painter.focus_ring_gap(area, 10, 0, theme);
        }

        brush.caption(label, Style::new(13, 400), area.offset(-1, -1), ink);
    }

    pub fn new(area: Rect, icon: IconKind) -> Self {
        Self {
            area,
            icon,
            label: "",
            split: false,
        }
    }

    pub fn label(mut self, label: &'a str) -> Self {
        self.label = label;
        self
    }

    pub fn split(mut self) -> Self {
        self.split = true;
        self
    }

    pub fn parts(&self) -> (Rect, Option<Rect>) {
        let area = self.area;

        if self.split {
            let width = area.height.min(area.width);
            let tail = Rect::new(area.right() - width, area.y, width, area.height);
            (
                Rect::from_edges(area.x, area.y, tail.x, area.bottom()),
                Some(tail),
            )
        } else {
            (area, None)
        }
    }

    pub fn paint(&self, brush: &mut Brush, state: State, split_state: State, slot: usize) {
        let (body, split) = self.parts();
        let theme = brush.theme;

        let ink = if state.disabled {
            theme.text3
        } else if state.selected || split.is_some() {
            theme.accent_text
        } else {
            theme.text1
        };
        let radius = 7;

        if split.is_some() || state.selected {
            let fill = theme
                .popover
                .lerp(theme.accent, if split.is_some() { 0.18 } else { 0.13 });
            brush.painter.fill(self.area, radius, fill);
        }

        let tile = Button::tile(body, Rgba::default())
            .radius(radius)
            .focus_gap(0);
        tile.hover(brush, state);
        tile.focus(brush, state);

        let icon = if self.label.is_empty() {
            body
        } else {
            let scale = brush.painter.scale();
            let width = scale.logical_ceil(brush.text.measure(self.label, CAPTION.scaled(scale)));
            let left = body.x + (body.width - (18 + 7 + width)) / 2;
            let caption = Rect::new(left + 25, body.y, width, body.height);
            brush.caption(self.label, CAPTION, caption, ink);
            Rect::new(left, body.y, 18, body.height)
        };
        brush.painter.glyph(slot, self.icon, icon, 18, ink);

        if let Some(tail) = split {
            let tile = Button::tile(tail, Rgba::default())
                .radius(radius)
                .focus_gap(0);
            tile.hover(brush, split_state);
            tile.focus(brush, split_state);
            Self::divider(brush, tail.x, tail);
            brush
                .painter
                .glyph(slot + 1, IconKind::ChevronDown, tail, 14, ink);
        }
    }

    /// Center a short group divider at the supplied boundary.
    pub fn divider(brush: &mut Brush, x: i32, row: Rect) {
        let height = 18.min(row.height);
        let rect = Rect::new(x, row.y + (row.height - height) / 2, 1, height);
        brush.painter.fill(rect, 0, brush.theme.border);
    }

    /// Paint a flat palette action, with a ring for the current choice.
    pub fn color_chip(brush: &mut Brush, area: Rect, color: Rgba, state: State) {
        let button = super::IconButton::flat_tile(area);
        button.hover(brush, state);
        button.focus(brush, state);
        let size = 14.min(area.width).min(area.height);
        let chip = Rect::new(
            area.x + (area.width - size) / 2,
            area.y + (area.height - size) / 2,
            size,
            size,
        );

        if state.selected {
            brush.painter.ring(chip, size / 2, 1, color);
            brush.painter.fill(chip.inset(3), size / 2, color);
        } else {
            brush.painter.fill(chip, size / 2, color);
        }
    }
}
