use crate::{Rect, text::Style};

use super::Brush;

/// Paint a themed progress track with a fractional fill.
///
/// ```
/// let draw = |brush: &mut stilra_ui::Brush| {
///     stilra_ui::widgets::progress_bar(brush, stilra_ui::Rect::new(0, 0, 100, 8), 0.5);
/// };
/// ```
pub fn progress_bar(brush: &mut Brush, track: Rect, fraction: f64) {
    brush
        .painter
        .fill(track, track.height / 2, brush.theme.track);
    let fill = Rect {
        width: (track.width as f64 * fraction.clamp(0.0, 1.0)) as i32,
        ..track
    };

    brush
        .painter
        .fill(fill, track.height / 2, brush.theme.accent);
}

/// Chrome and content bounds for a dialog in its own window.
///
/// ```text
/// use stilra_ui::{Rect, widgets::DialogFrame};
/// let frame = DialogFrame::new(Rect::new(0, 0, 620, 680));
/// assert_eq!(frame.content().x, 22);
/// ```
#[derive(Clone, Copy)]
pub struct DialogFrame(Rect, i32);

impl DialogFrame {
    pub fn new(bounds: Rect) -> Self {
        Self(bounds, 0)
    }

    /// Leave room for an identity header on an opaque surface without window controls.
    pub fn with_header(mut self, height: i32) -> Self {
        self.1 = height;
        self
    }

    pub fn tabs(self) -> Rect {
        let inset = self.inset();
        Rect::new(
            self.0.x + inset,
            self.0.y + 50 + self.1,
            (self.0.width - 2 * inset).max(0),
            42,
        )
    }

    pub fn content(self) -> Rect {
        let inset = self.inset();
        Rect::new(
            self.0.x + inset,
            self.0.y + 105 + self.1,
            (self.0.width - 2 * inset).max(0),
            (self.0.height - 185 - self.1).max(0),
        )
    }

    pub fn footer(self) -> Rect {
        let inset = self.inset();
        Rect::new(
            self.0.x + inset,
            self.0.bottom() - 47,
            (self.0.width - 2 * inset).max(0),
            34,
        )
    }

    fn inset(self) -> i32 {
        if self.1 > 0 { 24 } else { 22 }
    }

    pub fn paint(self, brush: &mut Brush, title: &str) {
        if self.1 > 0 {
            brush.window_background(self.0, false);
        } else {
            brush.popover(self.0, 14, true);

            for offset in [50, 92, self.0.height - 60] {
                brush.painter.line(
                    Rect::new(self.0.x, self.0.y + offset, self.0.width, 1),
                    brush.theme.separator,
                );
            }
        }

        let title_area = Rect::new(
            self.0.x + self.inset(),
            self.0.y + 8,
            (self.0.width - 90).max(0),
            34,
        );

        if self.1 > 0 {
            brush.label_left(title, Style::new(15, 600), title_area, brush.theme.text1);
        } else {
            brush.label_ellipsized(title, Style::new(15, 600), title_area, brush.theme.text1);
            let close = Rect::new(self.0.right() - 54, self.0.y + 9, 32, 32);
            super::Button::icon(close, crate::IconKind::Close, 0).paint(brush, Default::default());
        }
    }
}
