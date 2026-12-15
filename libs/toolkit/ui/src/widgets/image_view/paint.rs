mod header;
mod stage;

use crate::{
    Rect,
    interact::State,
    widgets::{Brush, Modal},
};

use super::{Control, ImageView, Layout};

impl ImageView {
    /// Draw at monotonic time `now`, which times any running transition or zoom.
    pub fn paint(&self, brush: &mut Brush, layout: &Layout, now: u64) {
        let units = brush.painter.scale().units();
        self.output
            .store(units, std::sync::atomic::Ordering::Relaxed);

        if !layout.standalone {
            Modal::paint_scrim(brush, layout.outer);
        }

        Modal::at(layout.card, 1).paint_card(brush);
        self.paint_header(brush, layout, now);
        self.paint_stage(brush, layout, now);
    }

    pub(super) fn button_state(&self, layout: &Layout, control: Control, area: Rect) -> State {
        State {
            hover: self.pointer.is_some_and(|(x, y)| area.contains(x, y)),
            focus: self.focus == Some(control),
            disabled: !layout.available(self, control),
            ..State::default()
        }
    }
}
