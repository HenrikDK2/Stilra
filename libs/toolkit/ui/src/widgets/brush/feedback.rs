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

    /// Paint a proportional scrollbar thumb for a scrollable viewport.
    pub fn scroll_thumb(&mut self, track: Rect, scroll: i32, max_scroll: i32) {
        self.scroll_thumb_feedback(track, scroll, max_scroll, 0.0);
    }

    /// Tint the thumb while its track is hovered or dragged.
    pub fn scroll_thumb_feedback(&mut self, track: Rect, scroll: i32, max_scroll: i32, tint: f32) {
        self.scroll_thumb_opacity(track, scroll, max_scroll, tint, 1.);
    }

    /// A fading thumb with independently sampled contrast and visibility.
    pub fn scroll_thumb_opacity(
        &mut self,
        track: Rect,
        scroll: i32,
        max_scroll: i32,
        tint: f32,
        opacity: f32,
    ) {
        if max_scroll == 0 || track.is_empty() || opacity <= 0. {
            return;
        }

        let height = (track.height * track.height / (track.height + max_scroll))
            .clamp(track.height.min(16), track.height);
        // Long, wrapped documents can scroll by millions of pixels.
        let travel = i64::from(track.height - height);
        let y = track.y + (travel * i64::from(scroll) / i64::from(max_scroll)) as i32;
        self.tint(
            Rect::new(track.x, y, track.width, height),
            track.width / 2,
            self.theme.border.lerp(self.theme.text2, tint),
            opacity,
        );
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
