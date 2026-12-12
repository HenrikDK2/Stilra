//! Rail pointer, keyboard and invalidation state of a screen.

use super::*;
use crate::popup::Detail;

impl Screen {
    /// The drawer shares the rail's paint buffer. Keep it for quick reopens,
    /// then release the spare capacity on the existing minute tick.
    pub(crate) fn trim_rail_pixels(&mut self) {
        if self.drawer.is_none() {
            self.pixels.shrink_to_fit();
        }
    }

    /// Advances the detail card animation; true while it needs another frame. Each
    /// animation frame repaints the whole surface because the rows move.
    pub(super) fn sync_card(&mut self, motion: crate::config::DockMotion) -> bool {
        let wanted = self.wanted_card();
        let now = std::time::Instant::now();
        let animate = motion == crate::config::DockMotion::Animate && crate::drawer::animated();
        let moving = self.expand.step(wanted, now) | self.options.slide.step(now, animate);

        if moving && let Some(first) = self.dirty.first_mut() {
            *first = true;
        }

        moving
    }

    /// Repaints the surface when the dashboard glass grows or shrinks, for example
    /// when a detail card opens.
    pub(super) fn sync_glass(&mut self) {
        let glass = match self.drawer {
            Some(_) => self.drawer_layout().glass,
            None => Default::default(),
        };

        if glass != self.glass {
            self.glass = glass;

            if let Some(first) = self.dirty.first_mut() {
                *first = true;
            }
        }
    }

    pub(super) fn drawer_marks(&self, sample: u64) -> crate::paint::Marks {
        crate::paint::Marks {
            pointer: self.drawer_pointer,
            playback: self.playback,
            media_name_hovered: self
                .drawer_click
                .is_some_and(|hit| hit.zone == crate::drawer::Zone::MediaName),
            sample,
            track: self.slider_drag.map(|(slot, _)| (slot, 1.)).or_else(|| {
                self.drawer_click
                    .filter(|hit| {
                        matches!(
                            hit.zone,
                            crate::drawer::Zone::Track(_) | crate::drawer::Zone::Seek(_)
                        )
                    })
                    .map(|hit| (hit.index, 0.65))
            }),
            focus: self.drawer_focus.current(),
            open: self.drawer.and(self.expand.slot),
            battery: self.drawer_battery(),
            usage: self.resource_usage(),
            actions: self.drawer_actions(),
        }
    }

    /// What the open detail card paints, while one shows.
    pub(super) fn card_view(&self, sample: u64) -> Option<crate::paint::CardView> {
        let card = self.drawer.and(self.drawer_card())?;
        let slot = self.expand.slot?;

        Some(crate::paint::CardView {
            card,
            control: crate::drawer::CONTROLS[slot],
            pointer: self.card_pointer,
            sample,
            hit: self.card_hit,
        })
    }

    pub fn damage_field_caret(&mut self, damage: stilra_ui::Rect) {
        self.reflow.expose(damage);
    }

    /// Repaint old and new indicator positions and dismiss popups anchored to moved cells.
    pub fn damage_indicators(&mut self, damage: stilra_ui::Rect) {
        self.reflow.expose(damage);
        self.tip_hovered(None);

        if self
            .app_menu
            .as_ref()
            .is_some_and(|menu| menu.tray.is_some())
        {
            self.close_app_menu();
        }
    }

    /// Repaints the dock widgets and open detail card that show `app_id`.
    pub fn invalidate_app_icon(&mut self, app_id: &str) {
        if self.options.control == Some(crate::popup::Control::Notifications)
            && self.options.rows.iter().any(|row| row.note == app_id)
        {
            self.options.refresh_art = true;
            self.damage_detail();
        }

        if let Some(ghost) = self.dock_preview.ghost
            && self
                .dock_preview
                .art
                .as_ref()
                .is_some_and(|art| art.icon == app_id)
        {
            self.reflow.expose(ghost);
        }

        let Some(rail) = &self.rail else { return };

        for (position, app) in rail.plan.apps.iter().enumerate() {
            if app.key == app_id
                && let Some(dirty) = self.dirty.get_mut(rail.dock_start() + position + 1)
            {
                *dirty = true;
            }
        }

        if self
            .app_menu
            .as_ref()
            .is_some_and(|menu| menu.shows_icon(app_id))
            && let Some(popup) = &mut self.popup
        {
            popup.dirty = true;
        }
    }

    /// Repaints the rail clock, and the calendar popup that shows the time too.
    pub fn invalidate_clock(&mut self) {
        if let Some(rail) = &self.rail {
            self.dirty[rail.widgets.len()] = true;
        }

        if self.detail == Some(crate::popup::Detail::Calendar)
            && let Some(popup) = &mut self.popup
        {
            popup.dirty = true;
        }
    }

    /// Pointer moved over rail widget `index`.
    pub fn hover_rail(&mut self, index: Option<usize>) {
        let Some(rail) = &mut self.rail else { return };
        let before = rail.pointer.hovered();

        if rail.pointer.track(index, stilra_wlclient::monotonic_ns()) {
            self.mark_rail(Some(Change {
                from: before,
                to: index,
            }));
        }
    }

    pub fn rail_button(&mut self, x: i32, y: i32, pressed: bool) -> Option<usize> {
        let rail = self.rail.as_mut()?;
        let before = rail.pointer.hovered();
        let hit = rail.pointer_hit(x, y);
        let (changed, action) = rail
            .pointer
            .button(hit, pressed, stilra_wlclient::monotonic_ns());

        if changed {
            self.mark_rail(Some(Change {
                from: before,
                to: hit.action(),
            }));
        }

        action
    }

    /// Keyboard focus moved to rail widget `index`.
    pub fn focus_rail(&mut self, index: Option<usize>) {
        let Some(rail) = &mut self.rail else { return };
        let change = rail.focus.set(index);

        self.mark_rail(change);
    }

    /// Keyboard focus left the surface: no rail focus ring.
    pub fn lose_keyboard(&mut self) {
        // A grabbed app menu takes focus from its parent when it maps.
        if self.app_menu.is_none() {
            self.set_drawer(None);

            if matches!(self.detail, Some(Detail::Calendar | Detail::Live)) {
                self.detail = None;
            }
        }

        let Some(rail) = &mut self.rail else { return };
        let change = rail.focus.sync(false);

        self.mark_rail(change);
    }

    fn mark_rail(&mut self, change: Option<Change>) {
        for index in change.into_iter().flat_map(Change::ids) {
            self.dirty[index + 1] = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_rail_releases_drawer_capacity_without_losing_painted_pixels() {
        let mut screen = Screen::default();
        let height = 1440;
        let rail = 83 * height;
        let drawer = 574 * height;
        screen.pixels.resize(drawer, 0x80a1b2c3);
        screen.pixels.truncate(rail);
        screen.drawer = Some(crate::drawer::View::Dashboard);
        screen.trim_rail_pixels();
        assert!(screen.pixels.capacity() >= drawer);

        screen.drawer = None;
        screen.trim_rail_pixels();
        assert_eq!(screen.pixels.capacity(), rail);
        assert!(screen.pixels.iter().all(|pixel| *pixel == 0x80a1b2c3));

        screen.pixels.resize(drawer, 0);
        assert!(screen.pixels[rail..].iter().all(|pixel| *pixel == 0));
    }
}
