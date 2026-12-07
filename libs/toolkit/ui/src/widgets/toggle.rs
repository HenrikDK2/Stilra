use super::Brush;
use crate::{Rect, interact::State};

/// On/off switch with a knob, 36x20 at the right edge of its rectangle.
///
/// ```
/// use stilra_ui::Rect;
/// use stilra_ui::widgets::Toggle;
///
/// let toggle = Toggle::new(Rect::new(0, 0, 200, 28), true);
/// assert_eq!(toggle.track().width, 36);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Toggle {
    rect: Rect,
    on: bool,
}

impl Toggle {
    pub fn new(rect: Rect, on: bool) -> Self {
        Self { rect, on }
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
        let fill = if self.on { theme.accent } else { theme.off };

        brush.painter.fill(track, 10, fill);
        brush.tint(track, 10, theme.hover, tint);
        brush.painter.ring(track, 10, 1, theme.border);

        let knob_x = if self.on {
            track.right() - 17
        } else {
            track.x + 3
        };
        let knob_ink = if self.on { theme.ink } else { theme.text2 };

        brush
            .painter
            .fill(Rect::new(knob_x, track.y + 3, 14, 14), 7, knob_ink);

        if state.focus {
            brush.painter.focus_ring(track, 10, theme);
        }
    }
}
