use crate::{IconKind, Rect, interact::State, text::Style};

use super::Brush;

/// A theme-aware checkbox with an optional label and mixed state.
///
/// ```text
/// use stilra_ui_controls::{Rect, widgets::Checkbox};
/// let control = Checkbox::new(Rect::new(0, 0, 220, 32), false)
///     .label("Include subfolders").mixed();
/// assert!(control.hit(80, 16));
/// ```
pub struct Checkbox<'a> {
    area: Rect,
    checked: Option<bool>,
    label: Option<&'a str>,
    tint: f32,
    amount: Option<f32>,
    off: Option<f32>,
}

impl<'a> Checkbox<'a> {
    pub fn new(area: Rect, checked: bool) -> Self {
        Self {
            area,
            checked: Some(checked),
            label: None,
            tint: 0.0,
            amount: None,
            off: None,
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

    /// Eased checked amount (0..=1) from [`Ease`](crate::interact::Ease): the fill and the
    /// mark cross-fade instead of snapping when the value flips.
    pub fn check_amount(mut self, amount: f32) -> Self {
        self.amount = Some(amount.clamp(0.0, 1.0));
        self
    }

    /// Eased disabled amount (0..=1): fill, mark, label and hover cross-fade to the
    /// disabled look instead of snapping; `state.disabled` is then ignored.
    pub fn disabled_amount(mut self, amount: f32) -> Self {
        self.off = Some(amount.clamp(0.0, 1.0));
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

        let off = self.off.unwrap_or(if state.disabled { 1.0 } else { 0.0 });

        brush.tint(self.area, 7, theme.hover, self.tint * (1.0 - off));

        let amount = self.amount.unwrap_or(if self.checked == Some(false) {
            0.0
        } else {
            1.0
        });
        let fill = theme.card.lerp(theme.accent, amount * (1.0 - off));
        brush.painter.fill(box_area, 5, fill);
        brush.painter.ring(box_area, 5, 1, theme.text3);

        if self.checked != Some(false) || amount > 0.0 {
            let mut ink = theme.ink.lerp(theme.text3, off);
            ink.alpha = (f32::from(ink.alpha) * amount) as u8;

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
                theme.text1.lerp(theme.text3, off),
            );
        }

        if state.focus {
            brush.painter.focus_ring(box_area, 5, theme);
        }
    }
}
