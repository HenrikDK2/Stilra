use crate::input::pointer::PointerEventState as _;
use crate::input::pointer::grab::PointerGrabState as _;
use crate::{
    drag::{DragState as _, tile::DragTileState as _},
    render::overview::OverviewState as _,
    state::{access::AccessState as _, arrange::ArrangeState as _},
};
mod api;
pub(crate) use api::OverviewInputState;

use super::{Cards, Fade, Session};
use crate::state::State;
use stilra_input::keys::{KEY_ESC, KEY_TAB, KEY_W};
use stilra_sys::time::monotonic_ns;
use wm_core::{focus::WORKSPACES, keymap::Mods};
use wm_input::cursor::DEFAULT;

const LEFT: u32 = 272;
/// Shift, Ctrl, Alt and Super keys pass through so held modifiers stay tracked.
const MODIFIER_KEYS: [u32; 8] = [42, 54, 29, 97, 56, 100, 125, 126];
const POINTING_HAND: u32 = 4;

impl OverviewInputState for State {
    fn overview_key(&mut self, key: u32, down: bool) -> bool {
        if self.session.lock.locked() {
            return false;
        }

        if self.render.anim.overview.session.is_some() {
            if down && key == KEY_ESC {
                self.finish_overview(true);
                return true;
            } else if down && matches!(key, KEY_TAB | KEY_W) {
                self.cycle_overview();
                return true;
            } else if down && !MODIFIER_KEYS.contains(&key) {
                return true;
            }
        } else if down
            && key == KEY_TAB
            && self.holding_window_move()
            && self
                .seat
                .keys
                .drag_tab(self.seat.binding(), Mods::from_xkb(self.seat.mods[0]))
            && !self.shortcuts_inhibited()
        {
            self.cycle_overview();
            return true;
        }

        false
    }

    fn overview_modifiers(&mut self, before: u32, after: u32) {
        let Some(hold) = self
            .render
            .anim
            .overview
            .session
            .as_ref()
            .map(|session| session.hold)
        else {
            return;
        };

        if hold != 0 && before & hold == hold && after & hold != hold {
            self.finish_overview(false);
        }
    }

    fn cycle_overview(&mut self) {
        if self.selection.drag_drop.is_some() || self.drag.is_some() && !self.holding_window_move()
        {
            return;
        }

        let current = self.model.active_workspace();

        let target = if self.holding_window_move() {
            Some((current + 1) % WORKSPACES)
        } else {
            self.occupied_workspaces()
                .min_by_key(|&workspace| (workspace <= current, workspace))
        };
        let Some(target) = target else {
            self.sync_overview_cards();
            return;
        };

        let now = monotonic_ns();

        if self.render.anim.overview.session.is_none() {
            // Shift starts tile placement during a move. Once Tab resolves the
            // chord as a workspace switch, keep the carried window floating.
            self.cancel_tile_preview();
            let monitor = self.model.focused_monitor();
            let enabled = self.drag.is_none() && self.seat.pointer_focus.buttons_held == 0;

            if self.outputs.get(monitor).is_none() {
                return;
            }

            let overview = &mut self.render.anim.overview;
            overview.output = Some(monitor);
            overview.session = Some(Session {
                origin: current,
                enabled,
                hold: self.seat.mods[0],
            });
            overview.enabled = enabled;
            overview.selection = [Fade::default(); WORKSPACES];
            overview.selection[current].target(1.0, now, 0);
            self.overview_fade(1.0, now);
            self.advance_overview(now);
            self.dirty.add(self.bounds());

            if enabled {
                self.pointer_leave();
            }
        }

        self.select_overview(target, now);
        self.sync_overview_cards();
        self.overview_pointer();
    }

    fn select_overview(&mut self, workspace: usize, now: u64) {
        let previous = self.model.active_workspace();

        if previous == workspace {
            return;
        }

        let duration = self.render.anim.overview_duration(135);
        let overview = &mut self.render.anim.overview;
        overview.selection[previous].target(0.0, now, duration);
        overview.selection[workspace].target(1.0, now, duration);

        // The carried window stays sharp in both miniature scenes and stays
        // under the pointer in the selected desktop while the overview fades.
        if self.drag.is_none() {
            overview.previous = Some(previous);
            overview.scene_mix = Fade {
                from: 1.0,
                to: 0.0,
                start: now,
                duration,
            };
        }

        self.switch_workspace(workspace);
        self.arrange();

        self.advance_overview(now);
        self.dirty.add(self.bounds());
    }

    fn finish_overview(&mut self, cancel: bool) {
        let Some(session) = self.render.anim.overview.session.take() else {
            return;
        };

        let now = monotonic_ns();

        if cancel {
            self.select_overview(session.origin, now);
        }

        let monitor = self.model.focused_monitor();
        self.render.anim.overview.cards = self.overview_cards(monitor);
        self.render.anim.overview.output = Some(monitor);
        self.overview_fade(0.0, now);
        self.overview_hit(None);
        self.advance_overview(now);
        self.dirty.add(self.bounds());

        if session.enabled {
            self.set_cursor_shape(DEFAULT);
            self.layer_pointer_mapped(false);
        }
    }

    fn overview_resume_pointer(&mut self) {
        let overview = &mut self.render.anim.overview;

        if self.drag.is_none()
            && self.seat.pointer_focus.buttons_held == 0
            && let Some(session) = &mut overview.session
            && !session.enabled
        {
            session.enabled = true;
            overview.enabled = true;
            self.pointer_leave();
            self.overview_pointer();
            self.refresh_overview(false);
        }
    }

    fn overview_fade(&mut self, target: f32, now: u64) {
        let distance = (self.render.anim.overview.entry.value(now) - target).abs();
        let duration = (self.render.anim.overview_duration(200) as f32 * distance).round() as u64;
        self.render
            .anim
            .overview
            .entry
            .target(target, now, duration);
    }

    fn advance_overview(&mut self, now: u64) {
        let overview = &mut self.render.anim.overview;

        if !overview.visible() && !overview.animating() {
            return;
        }

        // Only time that moved changes a running fade: damaging an unmoved one asks
        // for a frame that draws the same pixels, and on a clock that holds still
        // (the frozen test clock) every finished frame would ask for another. That
        // includes the last nanoseconds of a fade-out that already rounds to hidden.
        let changed = overview.animating() && now > overview.now;
        let whole = overview.fading();
        overview.now = now.max(overview.now);
        let locked = self.session.lock.locked();

        if locked {
            overview.session = None;
            overview.entry = Fade::default();
            overview.scene_mix = Fade::default();
            overview.pointer = Default::default();
        }

        if locked {
            self.damage_overview();
        } else if changed {
            self.refresh_overview(whole);
        }
    }

    fn overview_cards(&self, monitor: usize) -> Option<Cards> {
        self.outputs.get(monitor).and_then(|output| {
            Cards::new(
                output.canvas,
                output.scale.factor(),
                self.occupied_workspaces(),
            )
        })
    }

    fn sync_overview_cards(&mut self) {
        if self.render.anim.overview.session.is_none() {
            return;
        }

        let monitor = self.model.focused_monitor();
        let cards = self.overview_cards(monitor);
        let overview = &mut self.render.anim.overview;

        if overview.cards == cards && overview.output == Some(monitor) {
            return;
        }

        let moved = overview.output != Some(monitor);
        overview.cards = cards;
        overview.output = Some(monitor);

        // The monitor it left shows the desktop again.
        if moved {
            self.dirty.add(self.bounds());
        } else {
            self.refresh_overview(true);
        }

        // A held click belongs to the layout that received the press.
        self.overview_hit(None);
        let pointer = &mut self.render.anim.overview.pointer;

        if let Some(id) = pointer.pressed() {
            pointer.forget(id);
        }

        if cards.is_none() {
            self.finish_overview(false);
        } else {
            self.overview_pointer();
        }
    }

    fn overview_pointer(&mut self) -> bool {
        let overview = &self.render.anim.overview;

        if self.session.lock.locked() || !overview.session.is_some_and(|session| session.enabled) {
            return false;
        }

        let (x, y) = self.pointer.hover.position;
        let hit = overview
            .cards
            .and_then(|cards| cards.hit((x as i32, y as i32)));
        self.overview_hit(hit);

        true
    }

    fn overview_hit(&mut self, hit: Option<usize>) {
        let duration = self.render.anim.overview_duration(135);
        let overview = &mut self.render.anim.overview;

        if let Some(change) = overview.pointer.hover(hit) {
            let now = monotonic_ns();

            for id in change.ids() {
                overview.hover[id].target(u8::from(hit == Some(id)).into(), now, duration);
            }

            if let Some(id) = overview.pointer.pressed() {
                overview.press[id].target(u8::from(hit == Some(id)).into(), now, duration);
            }

            self.set_cursor_shape(if hit.is_some() {
                POINTING_HAND
            } else {
                DEFAULT
            });
            self.refresh_overview(false);
        }
    }

    fn overview_button(&mut self, button: u32, down: bool) -> bool {
        self.sync_overview_cards();
        let mask = 1u16.checked_shl(button.wrapping_sub(LEFT)).unwrap_or(0);
        let duration = self.render.anim.overview_duration(90);
        let overview = &mut self.render.anim.overview;
        let owned = overview.buttons & mask != 0;

        if !owned
            && (self.session.lock.locked()
                || !overview.session.is_some_and(|session| session.enabled))
        {
            return false;
        }

        if down {
            overview.buttons |= mask;
        } else {
            overview.buttons &= !mask;
        }

        if button == LEFT {
            let now = monotonic_ns();

            if down && let Some(id) = overview.pointer.press() {
                overview.press[id].target(1.0, now, duration);
            } else if !down && let Some(id) = overview.pointer.pressed() {
                overview.press[id].target(0.0, now, duration);

                if let Some(workspace) = overview
                    .pointer
                    .release()
                    .filter(|_| overview.session.is_some())
                {
                    self.select_overview(workspace, now);
                    self.finish_overview(false);
                }
            }

            self.advance_overview(now);
            self.refresh_overview(false);
        }

        if !down && self.render.anim.overview.session.is_none() {
            self.layer_pointer_mapped(false);
        }

        true
    }
}
