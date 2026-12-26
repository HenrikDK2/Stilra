use crate::{Rect, text::Style};

use super::Brush;

/// Paint a themed progress track with a fractional fill.
///
/// ```
/// let draw = |brush: &mut stilra_ui_dialogs::Brush| {
///     stilra_ui_dialogs::widgets::progress_bar(brush, stilra_ui_dialogs::Rect::new(0, 0, 100, 8), 0.5);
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
/// use stilra_ui_dialogs::{Rect, widgets::DialogFrame};
/// let frame = DialogFrame::new(Rect::new(0, 0, 620, 680));
/// assert_eq!(frame.content().x, 22);
/// ```
#[derive(Clone, Copy)]
pub struct DialogFrame(Rect, i32, bool);

impl DialogFrame {
    pub fn new(bounds: Rect) -> Self {
        Self(bounds, 0, false)
    }

    /// Leave room for an identity header on a window-filling background.
    pub fn with_header(mut self, height: i32) -> Self {
        self.1 = height;
        self
    }

    /// Paint a header frame's background as frosted window glass.
    pub fn with_glass(mut self, glass: bool) -> Self {
        self.2 = glass;
        self
    }

    /// Close button beside the title.
    pub fn close(self) -> Rect {
        Rect::new(self.0.right() - self.inset() - 32, self.0.y + 9, 32, 32)
    }

    /// Title strip that moves the window when dragged.
    pub fn title_bar(self) -> Rect {
        Rect::new(self.0.x, self.0.y, self.0.width, 50)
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

    /// Paint background and title; `close_tint` is the close button's pointer feedback.
    pub fn paint(self, brush: &mut Brush, title: &str, close_tint: f32) {
        if self.1 > 0 {
            brush.window_background(self.0, self.2);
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
            (self.0.width - 2 * self.inset() - 40).max(0),
            34,
        );

        brush.label_left(title, Style::new(15, 400), title_area, brush.theme.text1);
        super::Button::icon(self.close(), crate::IconKind::Close, 0)
            .pointer_tint(close_tint)
            .paint(brush, Default::default());
    }
}
