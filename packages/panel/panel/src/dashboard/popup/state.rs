//! Popup sizes and buffer state.

use super::*;

impl Screen {
    pub fn popup_button(&mut self, live: &mut crate::live::Capture, x: f64, y: f64, pressed: bool) {
        let Some(popup) = &mut self.popup else { return };
        let bounds = popup.bounds();

        match popup.detail {
            Detail::Live => {
                popup.dirty |= live.button(pressed, x as i32 - bounds.x, y as i32 - bounds.y);
            }
            Detail::Calendar => {
                let hit = self.calendar.hit(bounds, Some((x, y)));
                let (changed, action) =
                    self.calendar
                        .pointer
                        .button(hit, pressed, stilra_wlclient::monotonic_ns());
                popup.dirty |= changed;

                if action.is_some() || pressed && hit.action().is_none() {
                    popup.dirty |= self.calendar.click(action);
                }
            }
            _ => {}
        }
    }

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
            Some(Detail::Status(_)) | None => (0, 0),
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

impl Screen {
    /// Paints the open popup, reusing the screen's retained shapes.
    pub fn paint_popup(
        &mut self,
        shm: &WlShm,
        queue: &QueueHandle<State>,
        content: &mut Content,
        (desktop, frost): (&crate::desktop::Desktop, &stilra_app::Frost),
        live: &mut crate::live::Capture,
    ) -> Result<()> {
        let Some(popup) = &mut self.popup else {
            return Ok(());
        };

        self.calendar.month.today = content.clock.local_date;
        self.calendar.week_numbers = content.config.iso;

        let data = crate::details::DetailData {
            desktop,
            menu: self.app_menu.as_mut(),
            tip: self.tip.as_ref(),
            previews: self.previews.as_ref(),
            calendar: &self.calendar,
            live,
        };

        popup.paint(shm, queue, content, data, (&mut self.popup_shapes, frost))
    }
}
