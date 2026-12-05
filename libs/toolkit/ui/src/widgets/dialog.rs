use crate::{Rect, text::Style};

use super::Brush;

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
        Self::paint_frame(brush, self.card, 14);
    }

    /// Paint a themed card around bounds set by the caller's layout.
    pub fn paint_frame(brush: &mut Brush, bounds: Rect, radius: i32) {
        brush.painter.fill(bounds, radius, brush.theme.popover);
        brush.painter.ring(bounds, radius, 1, brush.theme.border);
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
        brush.painter.fill(self.backdrop, 0, brush.theme.shadow);
        brush.painter.fill(self.card, 14, brush.theme.popover);
        brush.label_left(title, Style::new(17, 650), area, brush.theme.text1);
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
