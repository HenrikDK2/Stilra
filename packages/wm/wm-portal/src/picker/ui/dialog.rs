//! Glass panel for picker bars; prompts use the shared `stilra_ui::widgets::Modal`.
use super::painter::Painter;
use stilra_ui::Rect;

pub const DIALOG_RADIUS: i32 = 20;

impl Painter<'_> {
    /// Opaque-enough glass: popover tint and a border.
    pub fn dialog(&mut self, rect: Rect) {
        self.brush().popover(rect, DIALOG_RADIUS, true);
    }
}
