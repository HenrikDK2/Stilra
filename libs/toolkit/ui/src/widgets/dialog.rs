use crate::{Rect, text::Style};

use super::{Brush, Button};

/// A centered modal with common title, row, footer and progress geometry.
/// ```
/// use stilra_ui::{Rect, widgets::DialogCard};
/// let dialog = DialogCard::centered(Rect::new(0, 0, 800, 600), 500, 300);
/// assert_eq!(dialog.footer().height, 34);
/// ```
#[derive(Clone, Copy)]
pub struct DialogCard {
    backdrop: Rect,
    card: Rect,
}

impl DialogCard {
    pub(super) const TITLE: Style = Style::new(17, 650);

    /// Center within an already width-constrained area.
    pub fn within(area: Rect, height: i32) -> Self {
        let card = Rect::new(
            area.x,
            area.y + (area.height - height) / 2,
            area.width,
            height,
        );
        Self {
            backdrop: area,
            card,
        }
    }

    pub fn bounds(self) -> Rect {
        self.card
    }

    /// Paint only the card and its border. The caller owns the surrounding scrim.
    pub fn paint_bordered(self, brush: &mut Brush) {
        brush.popover(self.card, 14, true);
    }

    pub fn centered(backdrop: Rect, width: i32, height: i32) -> Self {
        let width = width.min(backdrop.width.saturating_sub(24)).max(1);
        let card = Rect::new(
            backdrop.x + (backdrop.width - width) / 2,
            backdrop.y + (backdrop.height - height) / 2,
            width,
            height,
        );

        Self { backdrop, card }
    }

    pub fn row(self, offset: i32, height: i32) -> Rect {
        Rect::new(
            self.card.x + 16,
            self.card.y + offset,
            (self.card.width - 32).max(0),
            height,
        )
    }

    pub fn footer(self) -> Rect {
        self.row(self.card.height - 50, 34)
    }

    pub fn paint(self, brush: &mut Brush, title: &str) {
        self.paint_title(brush, title, self.row(12, 28));
    }

    pub fn paint_title(self, brush: &mut Brush, title: &str, area: Rect) {
        self.paint_scrim(brush);
        self.paint_content(brush, title, area);
    }

    pub fn paint_scrim(self, brush: &mut Brush) {
        brush.painter.fill(self.backdrop, 0, brush.theme.shadow);
    }

    pub fn paint_content(self, brush: &mut Brush, title: &str, area: Rect) {
        self.paint_bordered(brush);
        brush.label_ellipsized(title, Self::TITLE, area, brush.theme.text1);
    }
}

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
/// ```
/// use stilra_ui::{Rect, widgets::DialogFrame};
/// let frame = DialogFrame::new(Rect::new(0, 0, 620, 680));
/// assert_eq!(frame.content().x, 22);
/// ```
#[derive(Clone, Copy)]
pub struct DialogFrame(Rect);

impl DialogFrame {
    pub fn new(bounds: Rect) -> Self {
        Self(bounds)
    }

    pub fn close(self) -> Rect {
        Rect::new(self.0.right() - 54, self.0.y + 9, 32, 32)
    }

    pub fn tabs(self) -> Rect {
        Rect::new(self.0.x + 22, self.0.y + 50, (self.0.width - 44).max(0), 42)
    }

    pub fn content(self) -> Rect {
        Rect::new(
            self.0.x + 22,
            self.0.y + 105,
            (self.0.width - 44).max(0),
            (self.0.height - 185).max(0),
        )
    }

    pub fn footer(self) -> Rect {
        Rect::new(
            self.0.x + 22,
            self.0.bottom() - 47,
            (self.0.width - 44).max(0),
            34,
        )
    }

    pub fn paint(self, brush: &mut Brush, title: &str) {
        brush.popover(self.0, 14, true);

        for offset in [50, 92, self.0.height - 60] {
            brush.painter.line(
                Rect::new(self.0.x, self.0.y + offset, self.0.width, 1),
                brush.theme.separator,
            );
        }

        let title_area = Rect::new(self.0.x + 22, self.0.y + 8, (self.0.width - 90).max(0), 34);
        brush.label_ellipsized(title, Style::new(15, 650), title_area, brush.theme.text1);
        Button::new(self.close(), "×").paint(brush, Default::default());
    }
}
