//! Popup sizes and buffer state.

use super::*;
use crate::drawer::{POPOVER_GAP, POPOVER_SHADOW};
use crate::live::popover::HEADER_CENTER;

impl Detail {
    pub(super) fn vertical_offset(self, height: i32, anchor: Rect) -> i32 {
        match self {
            Detail::Workspace(_) => (24 + height / 2 - anchor.y - anchor.height / 2).max(0),
            Detail::Live => height / 2 - POPOVER_SHADOW - HEADER_CENTER,
            _ => 0,
        }
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        self.frost_region = Default::default();
        self.role.destroy();
        self.xdg.destroy();
        self.surface.destroy();
    }
}

impl Screen {
    pub(super) fn sync_live_popup(&mut self, live: &mut crate::live::Capture) -> bool {
        if self.detail == Some(Detail::Live)
            && self
                .popup
                .as_ref()
                .is_none_or(|popup| popup.detail != Detail::Live)
        {
            live.reset_page();
        }

        if let Some(popup) = self
            .popup
            .as_mut()
            .filter(|popup| popup.detail == Detail::Live)
        {
            if self.detail == Some(Detail::Live) {
                popup.dirty |= std::mem::take(&mut popup.closing);
            } else if self.detail.is_none() && popup.motion.height > 0 {
                popup.dirty |= !popup.closing;
                popup.closing = true;
                return true;
            }
        }

        false
    }

    pub(super) fn popup_anchor(&self, detail: Detail) -> Option<Rect> {
        let rail = self.rail.as_ref()?;

        let widget = match detail {
            Detail::Workspace(number) => rail
                .plan
                .numbers
                .iter()
                .position(|shown| *shown == number)
                .and_then(|index| rail.widgets.get(index)),
            // Status detail cards open inside the dashboard.
            Detail::Status(_) => None,
            Detail::Calendar => rail
                .widgets
                .iter()
                .find(|widget| matches!(widget.kind, crate::widgets::Kind::Clock)),
            Detail::AppTip(index) | Detail::AppMenu(index) | Detail::Previews(index) => {
                rail.widgets.get(index)
            }
            Detail::Live => rail
                .widgets
                .iter()
                .find(|widget| matches!(widget.kind, crate::widgets::Kind::Live(_))),
        }?;

        Some(Rect::new(
            0,
            widget.rect.y,
            crate::paint::RAIL_WIDTH,
            widget.rect.height,
        ))
    }

    pub fn popup_button(&mut self, live: &mut crate::live::Capture, x: f64, y: f64, pressed: bool) {
        let Some(popup) = &mut self.popup else { return };
        let bounds = popup.bounds();

        match popup.detail {
            Detail::Live => {
                if !popup.closing && popup.visible_bounds().contains(x as i32, y as i32) {
                    popup.dirty |= live.button(pressed, x as i32 - bounds.x, y as i32 - bounds.y);
                } else if pressed {
                    self.detail = None;
                }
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
                crate::live::popover::WIDTH + POPOVER_GAP + POPOVER_SHADOW,
                (live.popover().height + 2 * POPOVER_SHADOW).min(self.logical.1 as i32),
            ),
            Some(Detail::Workspace(_)) => (304, 136),
            Some(Detail::Calendar) => crate::calendar::SIZE,
            Some(Detail::Status(_)) | None => (0, 0),
        }
    }
}

impl Popup {
    pub(super) fn repaint_due(&self) -> bool {
        self.configured
            && (self.dirty
                || self.pointer_motion.frame_due()
                || self.motion.moving() && self.target.ready())
    }

    pub fn bounds(&self) -> Rect {
        let (gap, margin) = if self.detail == Detail::Live {
            (POPOVER_GAP, POPOVER_SHADOW)
        } else {
            (0, 0)
        };

        Rect::new(
            gap,
            margin,
            self.size.0 - gap - margin,
            self.size.1 - 2 * margin,
        )
    }

    pub fn visible_bounds(&self) -> Rect {
        if !self.configured {
            return Rect::default();
        }

        self.motion.revealed(self.bounds(), self.origin_y())
    }

    pub(super) fn origin_y(&self) -> i32 {
        self.anchor.center().1 - self.top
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
