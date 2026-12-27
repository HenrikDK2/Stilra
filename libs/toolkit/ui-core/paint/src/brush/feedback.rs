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
        let Some(thumb) = crate::thumb::bounds(track, scroll, max_scroll) else {
            return;
        };
        if opacity <= 0. {
            return;
        }
        self.tint(
            thumb,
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

impl Brush<'_, '_> {
    /// Draw a keyboard cursor inside a list or grid viewport without changing selection.
    pub fn item_focus(&mut self, rect: Rect, viewport: Rect) {
        let original = self.painter.clip();
        let clip = original.intersection(viewport);

        if !clip.is_empty() && rect.intersects(clip) {
            self.painter.set_clip(clip);
            self.painter.ring(rect, 8, 1, self.theme.focus);
            self.painter.set_clip(original);
        }
    }
}

#[test]
fn panel_shadow_changes_only_the_margin() {
    use crate::{Painter, Shapes, Text, Theme};
    let draw = |shadow| {
        let mut pixels = [0; 64 * 64];
        let mut shapes = Shapes::default();
        shapes.begin_frost(true);
        let mut text = Text::hermetic();
        let theme = Theme {
            frost: true,
            ..Theme::default()
        };
        let tint = crate::Rgba::new(90, 110, 130, 128);
        let mut painter = Painter::new(&mut pixels, (64, 64), 1, &mut shapes);
        let mut brush = painter.widgets(&mut text, &theme);
        let area = Rect::new(10, 10, 44, 44);
        if shadow {
            brush.shadowed_panel_glass(area, 6, 8, tint);
        } else {
            brush.glass_surface(area, 6, tint, true, false);
        }
        pixels
    };
    let plain = draw(false);
    let shadowed = draw(true);
    assert_eq!(plain[32 * 64 + 32], shadowed[32 * 64 + 32]);
    assert_ne!(plain[32 * 64 + 8], shadowed[32 * 64 + 8]);
}
