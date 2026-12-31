//! Rail pointer, keyboard and invalidation state of a screen.

use super::*;
use crate::dashboard::drawer::{CONTROLS, MediaFocus, Zone};
use crate::dashboard::popup::Detail;
use stilra_ui::interact::{Ease, PointerFeedback};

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
        let view = content.services.view();
        let targets = CONTROLS.map(|control| control.active(view));
        let active = feedback
            .active
            .get_or_insert_with(|| targets.map(Ease::resting));
        let mut moving = false;
        for (value, target) in active.iter_mut().zip(targets) {
            moving |= ease(value, target, sample);
        }

        let focus = self.drawer_input.focus.current();
        let title = self
            .drawer_input
            .hit
            .is_some_and(|hit| hit.zone == Zone::MediaName)
            || (focus
                == crate::dashboard::drawer::slot_of(crate::dashboard::popup::Control::Media)
                && self.playback.focus == MediaFocus::Title);
        moving |= ease(&mut feedback.title, title, sample);
        let drag = self.drawer_input.slider_drag.map(|(slot, _)| slot);
        let track = drag.or_else(|| {
            self.drawer_input
                .hit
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
        self.reconcile_media_focus();
        let wanted = self.wanted_card();
        // A section opens at its full height; later content changes animate.
        if let (Some(crate::dashboard::drawer::View::Section(_)), Some((slot, height))) =
            (self.drawer, wanted)
            && (self.expand.slot != Some(slot) || self.section_motion.moving())
        {
            self.expand.snap(slot, height);
        }
        if self.expand.settled_at(wanted) && !self.options.slide.moving() {
            return false;
        }

        let now = std::time::Instant::now();
        let animate =
            motion == crate::config::DockMotion::Animate && crate::dashboard::drawer::animated();
        let moving = self.expand.step(wanted, now, animate) | self.options.slide.step(now, animate);

        if let Some(first) = self.dirty.first_mut() {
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

        // A pre-existing full invalidation (resize, theme, etc.) wins.
        // Otherwise preserve child damage alongside both shadow extents.
        let previous = std::mem::replace(&mut self.glass, glass);
        let full = std::mem::replace(self.dirty.first_mut()?, true);
        (!full).then(|| {
            previous
                .union(glass)
                .inset(-crate::dashboard::drawer::POPOVER_SHADOW)
                .intersection(stilra_ui::Rect::new(
                    0,
                    0,
                    self.logical.0 as i32,
                    self.logical.1 as i32,
                ))
        })
    }

    pub(super) fn drawer_marks(&self, sample: u64) -> crate::dashboard::paint::Marks {
        crate::dashboard::paint::Marks {
            pointer: self.drawer_input.pointer,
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
            focus: self.drawer_input.focus.current(),
            open: self.drawer.and(self.expand.slot).map(|slot| {
                (
                    slot,
                    self.expand.height as f32 / self.expand.full_height.max(1) as f32,
                )
            }),
            battery: self.drawer_battery(),
            usage: self
                .resource_usage()
                .map(|u| panel_dashboard::ResourceUsage {
                    cpu: u.cpu,
                    ram: u.ram,
                }),
            actions: self.drawer_actions(),
        }
    }

    /// What the open detail card paints, while one shows.
    pub(super) fn card_view(&self, sample: u64) -> Option<crate::dashboard::paint::CardView> {
        let card = self.drawer.and(self.drawer_card())?;
        let slot = self.expand.slot?;

        Some(crate::dashboard::paint::CardView {
            card,
            control: crate::dashboard::drawer::CONTROLS[slot],
            pointer: self.drawer_input.card_pointer,
            sample,
            hit: self.drawer_input.card_hit,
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
        if self.options.control == Some(crate::dashboard::popup::Control::Notifications)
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
                let offset = self.dock_preview.gap.offset(position);
                if offset != 0 {
                    self.reflow.expose(
                        rail.widgets[rail.dock_start() + position]
                            .paint_bounds()
                            .offset(0, offset),
                    );
                }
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

        if self.detail == Some(crate::dashboard::popup::Detail::Calendar)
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
mod idle_tests;

#[cfg(test)]
mod section_height_tests;

#[cfg(test)]
mod glass_tests;
