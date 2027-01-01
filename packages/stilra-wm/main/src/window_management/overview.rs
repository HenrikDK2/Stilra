//! Opening, steering and closing the workspace overview: the parts that move windows
//! and the pointer. The cards and their fades are in `render::overview::input`.

use crate::drag::DragState as _;
use crate::drag::tile::DragTileState as _;
use crate::input::pointer::PointerEventState as _;
use crate::input::pointer::grab::PointerGrabState as _;
use crate::render::overview::OverviewState as _;
use crate::render::overview::Session;
use crate::render::overview::input::OverviewInputState as _;
use crate::state::State;
use crate::state::access::AccessState as _;
use crate::state::contracts::SeatInputLockState as _;
use crate::window_management::arrange::ArrangeState as _;
use stilra_input::keys::{KEY_ESC, KEY_TAB, KEY_W};
use stilra_sys::time::monotonic_ns;
use wm_core::focus::WORKSPACES;
use wm_core::keymap::Mods;
use wm_state::anim::overview::Fade;

const LEFT: u32 = 272;
/// Shift, Ctrl, Alt and Super keys pass through so held modifiers stay tracked.
const MODIFIER_KEYS: [u32; 8] = [42, 54, 29, 97, 56, 100, 125, 126];

/// Overview control of the compositor.
pub(crate) trait OverviewControlState {
    fn overview_key(&mut self, key: u32, down: bool) -> bool;
    /// Switches to the selection once a modifier held at opening is released.
    fn overview_modifiers(&mut self, before: u32, after: u32);
    fn cycle_overview(&mut self);
    fn select_overview(&mut self, workspace: usize, now: u64);
    fn finish_overview(&mut self, cancel: bool);
    fn overview_button(&mut self, button: u32, down: bool) -> bool;
    /// Routes the pointer again after [`OverviewInputState::sync_overview_cards`]
    /// closed the overview because no cards fit.
    ///
    /// [`OverviewInputState::sync_overview_cards`]: crate::render::overview::input::OverviewInputState
    fn settle_overview_pointer(&mut self);
}

impl OverviewControlState for State {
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
            self.settle_overview_pointer();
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
        self.settle_overview_pointer();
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

        self.close_overview(now, session.enabled);

        if session.enabled {
            self.layer_pointer_mapped(false);
        }
    }

    fn overview_button(&mut self, button: u32, down: bool) -> bool {
        self.sync_overview_cards();
        self.settle_overview_pointer();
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

    fn settle_overview_pointer(&mut self) {
        if std::mem::take(&mut self.render.anim.overview.repoint) {
            self.layer_pointer_mapped(false);
        }
    }
}
