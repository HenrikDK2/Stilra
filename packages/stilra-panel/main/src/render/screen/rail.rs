//! Rail pointer, keyboard and invalidation state of a screen.

use super::*;
use crate::drawer::{CONTROLS, MediaFocus, Zone};
use crate::popup::Detail;
use stilra_ui::interact::Ease;

#[derive(Default)]
pub(super) struct DrawerFeedback {
    active: Option<[Ease; CONTROLS.len()]>,
    title: Ease,
    focus: PointerFeedback<usize>,
    track: PointerFeedback<usize>,
}

fn ease(value: &mut Ease, target: bool, sample: u64) -> bool {
    if sample == u64::MAX {
        *value = Ease::resting(target);
        return false;
    }
    value.set(target, sample);
    value.amount(sample) != if target { 1. } else { 0. }
}

impl Screen {
    pub(super) fn sync_drawer_feedback(&mut self, content: &Content, sample: u64) -> bool {
        let feedback = &mut self.pointer_paint.drawer;
        if self.drawer.is_none() {
            *feedback = DrawerFeedback::default();
            return false;
        }
        let targets = CONTROLS.map(|control| control.active(&content.services));
        let active = feedback
            .active
            .get_or_insert_with(|| targets.map(Ease::resting));
        let mut moving = false;
        for (value, target) in active.iter_mut().zip(targets) {
            moving |= ease(value, target, sample);
        }

        let focus = self.drawer_focus.current();
        let title = self
            .drawer_click
            .is_some_and(|hit| hit.zone == Zone::MediaName)
            || (focus == crate::drawer::slot_of(crate::popup::Control::Media)
                && self.playback.focus == MediaFocus::Title);
        moving |= ease(&mut feedback.title, title, sample);
        let drag = self.slider_drag.map(|(slot, _)| slot);
        let track = drag.or_else(|| {
            self.drawer_click
                .filter(|hit| matches!(hit.zone, Zone::Track(_) | Zone::Seek(_)))
                .map(|hit| hit.index)
        });
        if sample == u64::MAX {
            feedback.focus = Default::default();
            feedback.track = Default::default();
        }
        let now = if sample == u64::MAX { 0 } else { sample };
        feedback.focus.update(focus, false, now);
        feedback.track.update(track, drag.is_some(), now);
        moving || feedback.focus.moving(sample, |_| true) || feedback.track.moving(sample, |_| true)
    }
}

#[test]
fn redirected_selection_settles_without_a_tail() {
    let mut value = Ease::resting(false);
    assert!(ease(&mut value, true, 0));
    let now = stilra_ui::interact::EASE_NS / 2;
    assert!(ease(&mut value, false, now));
    assert_eq!(value.amount(now), 0.5);
    assert!(!ease(&mut value, false, now * 3));
    assert!(!ease(&mut value, true, u64::MAX));
    assert_eq!(value.amount(now * 3), 1.);
}

impl Screen {
    /// The drawer shares the rail's paint buffer. Keep it for quick reopens,
    /// then release the spare capacity on drawer close or the minute tick.
    pub(crate) fn trim_rail_pixels(&mut self) {
        if self.drawer.is_none() {
            self.pixels.shrink_to_fit();
        }
    }

    /// Reclaim idle paint buffer capacity and retained shape masks once drawer and popup are closed.
    pub(crate) fn trim_idle_caches(&mut self) {
        // PERF: drop drawer/popup mask caches and spare pixel buffer capacity when idle.
        if self.drawer.is_none() {
            self.pixels.shrink_to_fit();
            self.shapes.clear_masks();
        }
        if self.popup.is_none() {
            self.popup_shapes.clear_masks();
        }
    }

    /// Advances the detail card animation; true while it needs another frame. Each
    /// animation frame repaints the whole surface because the rows move.
    pub(super) fn sync_card(&mut self, motion: crate::config::DockMotion) -> bool {
        let wanted = self.wanted_card();
        // A section opens at its full height; later content changes animate.
        if let (Some(crate::drawer::View::Section(_)), Some((slot, height))) = (self.drawer, wanted)
            && (self.expand.slot != Some(slot) || self.section_motion.moving())
        {
            self.expand.snap(slot, height);
        }
        if self.expand.settled_at(wanted) && !self.options.slide.moving() {
            return false;
        }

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
    pub(super) fn sync_glass(&mut self, glass: stilra_ui::Rect) -> Option<stilra_ui::Rect> {
        if glass == self.glass {
            return None;
        }

        // Repaint the complete scene for the frost protocol, but an isolated
        // drawer reveal can publish just the old and new shadow bounds.
        let previous = std::mem::replace(&mut self.glass, glass);
        let isolated = !self.dirty.iter().any(|d| *d)
            && self.reflow.clips().next().is_none()
            && self.reflow.moved().is_empty();
        *self.dirty.first_mut()? = true;
        isolated.then(|| {
            previous
                .union(glass)
                .inset(-crate::drawer::POPOVER_SHADOW)
                .intersection(stilra_ui::Rect::new(
                    0,
                    0,
                    self.logical.0 as i32,
                    self.logical.1 as i32,
                ))
        })
    }

    pub(super) fn drawer_marks(&self, sample: u64) -> crate::paint::Marks {
        crate::paint::Marks {
            pointer: self.drawer_pointer,
            playback: self.playback,
            title: self.pointer_paint.drawer.title.amount(sample),
            active: self
                .pointer_paint
                .drawer
                .active
                .unwrap_or_default()
                .map(|value| value.amount(sample)),
            keyboard: self.pointer_paint.drawer.focus,
            track: self.pointer_paint.drawer.track,
            sample,
            focus: self.drawer_focus.current(),
            open: self.drawer.and(self.expand.slot).map(|slot| {
                (
                    slot,
                    self.expand.height as f32 / self.expand.full_height.max(1) as f32,
                )
            }),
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

            if matches!(
                self.detail,
                Some(Detail::Calendar | Detail::Live | Detail::ZeroTier)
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

    #[test]
    fn idle_trim_clears_shape_masks_only_when_overlays_are_closed() {
        let mut screen = Screen::default();
        screen.shapes.rounded(120, 48, 12, 0);
        screen.popup_shapes.rounded(200, 120, 12, 0);
        assert!(screen.shapes.mask_bytes() > 0);
        assert!(screen.popup_shapes.mask_bytes() > 0);

        screen.drawer = Some(crate::drawer::View::Dashboard);
        screen.trim_idle_caches();
        assert!(screen.shapes.mask_bytes() > 0);
        assert_eq!(screen.popup_shapes.mask_bytes(), 0);

        screen.popup_shapes.rounded(200, 120, 12, 0);
        screen.drawer = None;
        screen.trim_idle_caches();
        assert_eq!(screen.shapes.mask_bytes(), 0);
        assert_eq!(screen.popup_shapes.mask_bytes(), 0);
    }
}

#[cfg(test)]
#[path = "rail/section_height_tests.rs"]
mod section_height_tests;
