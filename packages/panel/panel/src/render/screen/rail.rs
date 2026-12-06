//! Rail pointer, keyboard and invalidation state of a screen.

use super::*;
use crate::popup::Detail;

impl Screen {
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

        if self.drawer.is_some()
            && self
                .options
                .rows
                .iter()
                .any(|row| row.app_icon.as_deref() == Some(app_id))
        {
            self.damage_detail();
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
        let change = rail.pointer.hover(index);

        self.mark_rail(change);
    }

    /// Marks just the old and new pressed indicator cells.
    pub fn press_indicator(&mut self, position: Option<(i32, i32)>) {
        use crate::widgets::Kind;
        let Some(rail) = &mut self.rail else { return };
        let before = rail.pointer.pressed();

        let mut hover = None;

        if let Some((x, y)) = position {
            if let Some(index) = rail.hit(x, y).filter(|&index| {
                matches!(
                    rail.widgets[index].kind,
                    Kind::Status(_) | Kind::Tray(_) | Kind::Layout(_) | Kind::Clock
                )
            }) {
                hover = rail.pointer.hover(Some(index));
                rail.pointer.press();
            }
        } else {
            rail.pointer.release();
        }

        let after = rail.pointer.pressed();
        self.mark_rail(hover);

        if before != after {
            self.mark_rail(Some(Change {
                from: before,
                to: after,
            }));
        }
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

            if matches!(
                self.detail,
                Some(
                    Detail::Calendar | Detail::Live | Detail::Status(crate::popup::Control::Media)
                )
            ) {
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
