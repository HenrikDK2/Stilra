//! Popup sizes and buffer state.

use super::*;
use crate::drawer::{POPOVER_GAP, POPOVER_RADIUS, POPOVER_SHADOW};
use crate::live::popover::HEADER_CENTER;

impl Detail {
    pub(super) fn reveals(self) -> bool {
        matches!(
            self,
            Self::Calendar | Self::Live | Self::ZeroTier | Self::AppTip(_)
        )
    }

    pub(super) fn vertical_offset(self, height: i32, anchor: Rect) -> i32 {
        match self {
            Detail::Workspace(_) => (24 + height / 2 - anchor.y - anchor.height / 2).max(0),
            Detail::Live | Detail::ZeroTier => height / 2 - POPOVER_SHADOW - HEADER_CENTER,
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
    pub(super) fn drop_closed_popup(&mut self) {
        if self.drawer.is_none()
            && self.detail.is_none()
            && self
                .popup
                .as_ref()
                .is_some_and(|popup| matches!(popup.detail, Detail::Calendar | Detail::ZeroTier))
        {
            self.return_popup_keyboard_focus();
        }

        self.popup.take();
    }

    /// Steps the body height of an open Sharing, ZeroTier or menu popup towards its page height. Returns
    /// the surface height to request while that animation runs, `None` for other popups.
    pub(super) fn fit_popup(
        &mut self,
        wanted: i32,
        motion: crate::config::DockMotion,
    ) -> Option<i32> {
        let popup = self.popup.as_mut().filter(|popup| {
            matches!(
                popup.detail,
                Detail::Live | Detail::ZeroTier | Detail::AppMenu(_)
            ) && self.detail == Some(popup.detail)
                && !popup.closing
        })?;
        let margin = popup.margin();
        let body = wanted - margin;
        let on = motion == crate::config::DockMotion::Animate;

        let before = popup.fit.height;

        popup
            .fit
            .step_with((0, body), std::time::Instant::now(), on);
        popup.dirty |= popup.fit.height != before;

        Some(wanted.max(popup.fit.extent() + margin))
    }

    pub(super) fn sync_popup_reveal(&mut self, live: &mut crate::live::Capture) -> bool {
        if self.detail == Some(Detail::Live)
            && self
                .popup
                .as_ref()
                .is_none_or(|popup| popup.detail != Detail::Live)
        {
            live.reset_page();
        }

        if let Some(popup) = self.popup.as_mut().filter(|popup| popup.detail.reveals()) {
            if self.detail == Some(popup.detail) {
                popup.dirty |= std::mem::take(&mut popup.closing);
            } else if self.detail.is_none() && self.drawer.is_none() && popup.motion.height > 0 {
                if !popup.closing && popup.detail == Detail::Calendar {
                    self.calendar.pointer = Default::default();
                }

                popup.dirty |= !popup.closing;
                popup.closing = true;
                return true;
            }
        }

        false
    }

    pub(crate) fn calendar_surface(&self) -> bool {
        self.popup
            .as_ref()
            .is_some_and(|popup| popup.detail == Detail::Calendar && popup.motion.height > 0)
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
            Detail::Calendar => rail.widgets.last(),
            Detail::AppTip(index) | Detail::AppMenu(index) | Detail::Previews(index) => {
                rail.widgets.get(index)
            }
            Detail::ZeroTier => rail.widgets.get(rail.zerotier_index()),
            Detail::Live => rail.widgets.get(rail.live_index()),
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
                if self.detail != Some(Detail::Calendar) {
                    return;
                }

                let position = popup.revealed_position(Some((x, y)));

                if position.is_none() && pressed {
                    self.detail = None;
                    return;
                }

                let hit = self.calendar.hit(bounds, position);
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
            Some(Detail::AppTip(_)) => self.tip.as_ref().map_or((0, 0), |tip| {
                let (width, height) = tip.widget().size();

                (
                    width + POPOVER_GAP + POPOVER_SHADOW,
                    height + 2 * POPOVER_SHADOW,
                )
            }),
            Some(Detail::Previews(_)) => self
                .previews
                .as_ref()
                .map_or((0, 0), crate::previews::Previews::size),
            Some(Detail::ZeroTier) => (
                crate::drawer::CONTENT_WIDTH + POPOVER_GAP + POPOVER_SHADOW,
                (self.zerotier.reserved_height() + 2 * POPOVER_SHADOW).min(self.logical.1 as i32),
            ),
            Some(Detail::Live) => (
                crate::live::popover::WIDTH + POPOVER_GAP + POPOVER_SHADOW,
                (live.popover().height + 2 * POPOVER_SHADOW).min(self.logical.1 as i32),
            ),
            Some(Detail::Workspace(_)) => (304, 136),
            Some(Detail::Calendar) => {
                let (width, height) = crate::calendar::SIZE;
                (
                    width + POPOVER_GAP + POPOVER_SHADOW,
                    height + 2 * POPOVER_SHADOW,
                )
            }
            Some(Detail::Status(_)) | None => (0, 0),
        }
    }
}

// Reserve the expanded surface once. Exclude its transparent tail from input
// without asking the compositor to reposition on every disclosure frame.
pub(super) struct PanelClip {
    region: wayland_client::protocol::wl_region::WlRegion,
    height: i32,
    width: i32,
}

impl PanelClip {
    pub(super) fn new(compositor: &WlCompositor, queue: &QueueHandle<State>) -> Self {
        Self {
            region: compositor.create_region(queue, ()),
            height: 0,
            width: 0,
        }
    }

    pub(super) fn apply(
        &mut self,
        surface: &WlSurface,
        (width, height): (i32, i32),
        wanted: i32,
    ) -> i32 {
        let body = wanted.min(height - 2 * POPOVER_SHADOW).max(0);
        if self.height != body || self.width != width {
            if self.width > 0 {
                self.region
                    .subtract(0, 0, self.width, self.height + 2 * POPOVER_SHADOW);
            }
            self.region.add(0, 0, width, body + 2 * POPOVER_SHADOW);
            surface.set_input_region(Some(&self.region));
            self.width = width;
            self.height = body;
        }
        body
    }
}

impl Drop for PanelClip {
    fn drop(&mut self) {
        self.region.destroy();
    }
}

impl Popup {
    /// Surface height outside the body: shadow margins of a revealing popover.
    pub(super) fn margin(&self) -> i32 {
        if self.detail.reveals() {
            2 * POPOVER_SHADOW
        } else {
            0
        }
    }

    pub(super) fn repaint_due(&self) -> bool {
        self.configured
            && (self.dirty
                || self.fit.moving()
                || self.pointer_motion.frame_due()
                || self.motion.moving() && self.target.ready())
    }

    pub fn bounds(&self) -> Rect {
        let (gap, margin) = if self.detail.reveals() {
            (POPOVER_GAP, POPOVER_SHADOW)
        } else {
            (0, 0)
        };

        Rect::new(
            gap,
            margin,
            self.size.0 - gap - margin,
            self.clip
                .as_ref()
                .map_or(self.size.1 - 2 * margin, |clip| clip.height),
        )
    }

    pub fn visible_bounds(&self) -> Rect {
        if !self.configured {
            return Rect::default();
        }

        self.motion.revealed(self.bounds(), self.origin_y())
    }

    pub fn revealed_position(&self, position: Option<(f64, f64)>) -> Option<(f64, f64)> {
        position.filter(|&(x, y)| {
            let glass = self.visible_bounds();

            if self.closing || !glass.contains(x.floor() as i32, y.floor() as i32) {
                return false;
            }

            let radius =
                f64::from(POPOVER_RADIUS).min(f64::from(glass.width.min(glass.height)) / 2.);
            let horizontal = (x - f64::from(glass.x)).min(f64::from(glass.right()) - x);
            let vertical = (y - f64::from(glass.y)).min(f64::from(glass.bottom()) - y);
            let dx = (radius - horizontal).max(0.);
            let dy = (radius - vertical).max(0.);
            dx * dx + dy * dy <= radius * radius
        })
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
            zerotier: &mut self.zerotier,
        };

        popup.paint(shm, queue, content, data, (&mut self.popup_shapes, frost))
    }
}
