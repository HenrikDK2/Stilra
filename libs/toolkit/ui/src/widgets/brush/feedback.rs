use crate::{Rect, Rgba};

use super::Brush;

impl Brush<'_, '_> {
    /// Paint a themed tint with a sampled pointer-feedback amount.
    pub fn tint(&mut self, area: Rect, radius: i32, mut color: Rgba, amount: f32) {
        color.alpha = (f32::from(color.alpha) * amount) as u8;

        if color.alpha != 0 {
            self.painter.fill(area, radius, color);
        }
    }

    /// Paint one themed popover following up to three overlapping toolbar rows.
    /// Use empty rectangles for unused rows.
    pub fn stacked_popover(&mut self, rows: [Rect; 3], radius: i32, margin: i32) {
        if rows[1].is_empty() {
            self.shadowed_popover(rows[0], radius, margin);
            return;
        }

        let strength = self.theme.shadow;
        let shadow = Rgba {
            alpha: strength.alpha / 5,
            ..strength
        };

        for spread in [margin, margin / 2, margin / 4] {
            self.painter.stacked_rows(rows, radius, spread, 0, shadow);
        }

        let background = Self::solid_window_color(self.theme, false);
        self.painter.stacked_rows(rows, radius, 0, 0, background);
        self.painter
            .stacked_rows(rows, radius, 0, 1, self.theme.border);
    }
}
