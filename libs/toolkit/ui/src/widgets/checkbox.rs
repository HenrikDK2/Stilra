use crate::{IconKind, Rect, interact::State, text::Style};

use super::Brush;

/// A theme-aware checkbox with an optional label and mixed state.
///
/// ```text
/// use stilra_ui::{Rect, widgets::Checkbox};
/// let control = Checkbox::new(Rect::new(0, 0, 220, 32), false)
///     .label("Include subfolders").mixed();
/// assert!(control.hit(80, 16));
/// ```
pub struct Checkbox<'a> {
    area: Rect,
    checked: Option<bool>,
    label: Option<&'a str>,
    tint: f32,
}

impl<'a> Checkbox<'a> {
    pub fn new(area: Rect, checked: bool) -> Self {
        Self {
            area,
            checked: Some(checked),
            label: None,
            tint: 0.0,
        }
    }

    pub fn label(mut self, label: &'a str) -> Self {
        self.label = Some(label);
        self
    }

    pub fn mixed(mut self) -> Self {
        self.checked = None;
        self
    }

    pub fn pointer_tint(mut self, tint: f32) -> Self {
        self.tint = tint;
        self
    }

    pub fn hit(&self, x: i32, y: i32) -> bool {
        self.area.contains(x, y)
    }

    pub fn paint(&self, brush: &mut Brush, state: State) {
        let box_area = self
            .area
            .place(19, 19, if self.label.is_some() { 0. } else { 0.5 }, 0.5);
        let theme = brush.theme;

        if !state.disabled {
            brush.tint(self.area, 7, theme.hover, self.tint);
        }

        let fill = if self.checked == Some(false) || state.disabled {
            theme.card
        } else {
            theme.accent
        };
        brush.painter.fill(box_area, 5, fill);
        brush.painter.ring(box_area, 5, 1, theme.text3);

        if self.checked != Some(false) {
            let ink = if state.disabled {
                theme.text3
            } else {
                theme.ink
            };

            if self.checked.is_none() {
                brush.painter.fill(box_area.place(9, 2, 0.5, 0.5), 1, ink);
            } else {
                brush.painter.glyph(1, IconKind::Check, box_area, 13, ink);
            }
        }

        if let Some(label) = self.label {
            let area = Rect::new(
                box_area.right() + 10,
                self.area.y,
                (self.area.width - 29).max(0),
                self.area.height,
            );
            brush.label_left(
                label,
                Style::new(14, 450),
                area,
                if state.disabled {
                    theme.text3
                } else {
                    theme.text1
                },
            );
        }

        if state.focus {
            brush.painter.focus_ring(box_area, 5, theme);
        }
    }
}
