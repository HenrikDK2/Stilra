use super::{Fade, Overview, Session};
use crate::handlers::cursor_shape::DEFAULT;
use crate::state::State;
use stilra_sys::time::monotonic_ns;
use wm_core::{
    focus::WORKSPACES,
    keymap::{KEY_TAB, SHIFT, SUPER},
};

const LEFT: u32 = 272;
const ESCAPE: u32 = 1;
const LEFT_SHIFT: u32 = 42;
const RIGHT_SHIFT: u32 = 54;
const POINTING_HAND: u32 = 4;

impl State {
    pub(crate) fn overview_key(&mut self, key: u32, down: bool) -> bool {
        if self.session_lock.locked() {
            return false;
        }

        if self.anim.overview.session.is_some() {
            if down && key == ESCAPE {
                self.finish_overview(true);
                return true;
            } else if down && key == KEY_TAB {
                self.cycle_overview();
                return true;
            } else if down && !matches!(key, LEFT_SHIFT | RIGHT_SHIFT) {
                return true;
            }
        } else if down
            && key == KEY_TAB
            && self.mods[0] == (SHIFT | SUPER)
            && self.holding_window_move()
            && !self.shortcuts_inhibited()
        {
            self.cycle_overview();
            return true;
        }

        false
    }

    pub(crate) fn cycle_overview(&mut self) {
        if self.drag_drop.is_some() || self.drag.is_some() && !self.holding_window_move() {
            return;
        }

        let current = self.model.active_workspace();
        let now = monotonic_ns();

        if self.anim.overview.session.is_none() {
            // Shift starts tile placement during a move. Once Tab resolves the
            // chord as a workspace switch, keep the carried window floating.
            self.cancel_tile_preview();
            let monitor = self.model.focused_monitor();
            let enabled = self.drag.is_none() && self.pointer_focus.buttons_held == 0;
            let Some(output) = self.outputs.get(monitor) else {
                return;
            };

            let overview = &mut self.anim.overview;
            overview.grid = Some(Overview::grid(output.canvas, output.scale.factor()));
            overview.output = Some(monitor);
            overview.session = Some(Session {
                origin: current,
                enabled,
            });
            overview.enabled = enabled;
            overview.selection = [Fade::default(); WORKSPACES];
            overview.selection[current].target(1.0, now, 0);
            self.overview_fade(1.0, now);
            self.restore_frame_image();

            if enabled {
                self.pointer_leave();
            }
        }

        self.select_overview((current + 1) % WORKSPACES, now);
        self.overview_pointer();
    }

    fn select_overview(&mut self, workspace: usize, now: u64) {
        let previous = self.model.active_workspace();

        if previous == workspace {
            return;
        }

        let duration = self.anim.overview_duration(135);
        let overview = &mut self.anim.overview;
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

    pub(crate) fn finish_overview(&mut self, cancel: bool) {
        let Some(session) = self.anim.overview.session.take() else {
            return;
        };

        let now = monotonic_ns();

        if cancel {
            self.select_overview(session.origin, now);
        }

        self.overview_fade(0.0, now);
        self.overview_hit(None);
        self.advance_overview(now);
        self.dirty.add(self.bounds());

        if session.enabled {
            self.set_cursor_shape(DEFAULT);
            self.layer_pointer_mapped();
        }
    }

    pub(crate) fn overview_resume_pointer(&mut self) {
        let overview = &mut self.anim.overview;

        if self.drag.is_none()
            && self.pointer_focus.buttons_held == 0
            && let Some(session) = &mut overview.session
            && !session.enabled
        {
            session.enabled = true;
            overview.enabled = true;
            self.pointer_leave();
            self.overview_pointer();
            self.dirty.add(self.bounds());
        }
    }

    fn overview_fade(&mut self, target: f32, now: u64) {
        let distance = (self.anim.overview.entry.value(now) - target).abs();
        let duration = (self.anim.overview_duration(200) as f32 * distance).round() as u64;
        self.anim.overview.entry.target(target, now, duration);
    }

    pub(crate) fn advance_overview(&mut self, now: u64) {
        let overview = &mut self.anim.overview;

        if !overview.visible() && !overview.animating() {
            return;
        }

        let changed = overview.animating();
        overview.now = now.max(overview.now);

        if self.session_lock.locked() {
            overview.session = None;
            overview.entry = Fade::default();
            overview.scene_mix = Fade::default();
            overview.pointer = Default::default();
        }

        if changed || !overview.visible() {
            self.dirty.add(self.bounds());
        }
    }

    pub(crate) fn overview_pointer(&mut self) -> bool {
        let overview = &self.anim.overview;

        if self.session_lock.locked() || !overview.session.is_some_and(|session| session.enabled) {
            return false;
        }

        let (x, y) = self.host.position;
        let hit = overview
            .grid
            .and_then(|grid| grid.hit((x as i32, y as i32)));
        self.overview_hit(hit);

        true
    }

    fn overview_hit(&mut self, hit: Option<usize>) {
        let duration = self.anim.overview_duration(135);
        let overview = &mut self.anim.overview;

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
            self.dirty.add(self.bounds());
        }
    }

    pub(crate) fn overview_button(&mut self, button: u32, down: bool) -> bool {
        let mask = 1u16.checked_shl(button.wrapping_sub(LEFT)).unwrap_or(0);
        let duration = self.anim.overview_duration(90);
        let overview = &mut self.anim.overview;
        let owned = overview.buttons & mask != 0;

        if !owned
            && (self.session_lock.locked()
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
            self.dirty.add(self.bounds());
        }

        if !down && self.anim.overview.session.is_none() {
            self.layer_pointer_mapped();
        }

        true
    }
}
