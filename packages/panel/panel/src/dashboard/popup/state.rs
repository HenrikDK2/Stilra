//! Content state of a popup that changes without a new surface: scale, pages, status text.

use super::*;

impl Screen {
    pub(super) fn popup_size(
        &mut self,
        live: &mut crate::live::Capture,
        text: &mut stilra_ui::Text,
    ) -> (i32, i32) {
        match self.detail {
            Some(Detail::AppMenu(_)) => self
                .app_menu
                .as_mut()
                .map_or((0, 0), |menu| menu.size(text, self.scale)),
            Some(Detail::AppTip(_)) => self.tip.as_ref().map_or((0, 0), |tip| tip.widget().size()),
            Some(Detail::Previews(_)) => self
                .previews
                .as_ref()
                .map_or((0, 0), crate::previews::Previews::size),
            Some(Detail::Live) => (
                crate::live::popover::WIDTH,
                live.popover().height.min(self.logical.1 as i32),
            ),
            Some(Detail::Workspace(_)) => (304, 136),
            Some(Detail::Calendar) => crate::calendar::SIZE,
            _ => (304, 104),
        }
    }
}

impl Popup {
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.size.0, self.size.1)
    }

    pub fn preview_configured(&self) -> bool {
        self.configured && matches!(self.detail, Detail::Previews(_))
    }

    /// The surface scale changed: drop the buffer and repaint at the new size.
    pub fn rescale(&mut self) {
        self.target.reset();
        self.pixels.clear();
        self.dirty = true;
    }
}
