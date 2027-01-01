use crate::render::overview::OverviewState as _;
use crate::state::access::AccessState as _;
use crate::state::contracts::SeatCursorShapeState as _;
use wm_state::anim::overview::Fade;
mod api;
mod cards;
pub(crate) use api::OverviewInputState;

use super::Cards;
use crate::state::State;
use stilra_sys::time::monotonic_ns;
use wm_input::cursor::DEFAULT;

const POINTING_HAND: u32 = 4;

impl OverviewInputState for State {
    fn close_overview(&mut self, now: u64, enabled: bool) {
        let monitor = self.model.focused_monitor();
        self.render.anim.overview.cards = self.overview_cards(monitor);
        self.render.anim.overview.output = Some(monitor);
        self.overview_fade(0.0, now);
        self.overview_hit(None);
        self.advance_overview(now);
        self.dirty.add(self.bounds());

        if enabled {
            self.set_cursor_shape(DEFAULT);
        }
    }

    fn resume_overview_session(&mut self) -> bool {
        let overview = &mut self.render.anim.overview;

        if self.drag.is_none()
            && self.seat.pointer_focus.buttons_held == 0
            && let Some(session) = &mut overview.session
            && !session.enabled
        {
            session.enabled = true;
            overview.enabled = true;

            return true;
        }

        false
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
        cards::sync(self);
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
}
