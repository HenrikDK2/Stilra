use super::Brush;
use crate::{Rect, interact::State};

/// On/off switch with a knob, 36x20 at the right edge of its rectangle.
///
/// ```text
/// use stilra_ui_controls::Rect;
/// use stilra_ui_controls::widgets::Toggle;
///
/// let toggle = Toggle::new(Rect::new(0, 0, 200, 28), true);
/// assert_eq!(toggle.track().width, 36);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Toggle {
    rect: Rect,
    on: bool,
    compact: bool,
}

impl Toggle {
    pub fn new(rect: Rect, on: bool) -> Self {
        Self {
            rect,
            on,
            compact: false,
        }
    }

    /// Use a solid neutral off track with a light thumb on a glass surface.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    /// The switch itself inside the row rectangle.
    pub fn track(&self) -> Rect {
        self.rect.place(36, 20, 1., 0.5)
    }

    pub fn paint(&self, brush: &mut Brush, state: State) {
        self.paint_feedback(brush, state, 0.);
    }

    pub fn paint_feedback(&self, brush: &mut Brush, state: State, tint: f32) {
        let theme = brush.theme;
        let track = self.track();

        let fill = match (self.on, self.compact) {
            (true, _) => theme.accent,
            (false, true) => crate::Rgba {
                alpha: 255,
                ..theme.glass.lerp(theme.text2, 0.53)
            },
            (false, false) => theme.off,
        };

        brush.painter.fill(track, 10, fill);
        brush.tint(track, 10, theme.hover, tint);

        if !self.compact {
            brush.painter.ring(track, 10, 1, theme.border);
        }

        let knob_x = if self.on {
            track.right() - 17
        } else {
            track.x + 3
        };

        let knob_ink = match (self.on, self.compact) {
            (true, _) => theme.ink,
            (false, true) => theme.text1,
            (false, false) => theme.text2,
        };

        brush
            .painter
            .fill(Rect::new(knob_x, track.y + 3, 14, 14), 7, knob_ink);

        if state.focus {
            brush.painter.focus_ring(track, 10, theme);
        }
    }
}
