//! Height animation of the dashboard detail card.

use std::time::{Duration, Instant};
use stilra_ui::Rect;

pub const POPOVER_GAP: i32 = 8;
pub const POPOVER_SHADOW: i32 = 3;
pub const POPOVER_RADIUS: i32 = 12;
const REVEAL: i32 = 1000;

/// Time the card takes to open or close at time scale 1 and motion speed 1.
const DURATION_MS: u64 = 180;

/// The card's open/close time under the session's motion speed (`STILRA_MOTION_SPEED`).
fn duration() -> Duration {
    static BASE: std::sync::OnceLock<Duration> = std::sync::OnceLock::new();

    *BASE.get_or_init(|| {
        let nanos = stilra_app::motion::MotionPreference::session().duration_ns(DURATION_MS);

        Duration::from_nanos(nanos)
    })
}

/// The card that is open or closing, and its animated height.
#[derive(Default)]
pub struct Expand {
    /// Slot of the control whose card shows; kept while it closes.
    pub slot: Option<usize>,
    pub height: i32,
    /// Full card height, retained while the animation targets zero.
    pub full_height: i32,
    target: i32,
    from: i32,
    start: Option<Instant>,
}

impl Expand {
    pub fn reveal_step(
        &mut self,
        open: bool,
        now: Instant,
        motion: crate::config::DockMotion,
    ) -> bool {
        self.step_towards(
            open.then_some((0, REVEAL)),
            now,
            motion == crate::config::DockMotion::Animate && animated(),
        )
    }

    /// Reveal the same rounded surface from the source edge and center.
    pub fn revealed(&self, body: Rect, origin_y: i32) -> Rect {
        let hidden = REVEAL - self.height;
        let origin = origin_y.clamp(body.y, body.bottom());
        let top = body.y + (origin - body.y) * hidden / REVEAL;
        let bottom = body.bottom() - (body.bottom() - origin) * hidden / REVEAL;
        let x = body.x - POPOVER_GAP * hidden / REVEAL;

        Rect::new(x, top, body.width * self.height / REVEAL, bottom - top)
    }

    pub fn moving(&self) -> bool {
        self.start.is_some()
    }

    /// The largest height the animation passes through: what a surface must hold.
    pub fn extent(&self) -> i32 {
        if self.moving() {
            self.height.max(self.target)
        } else {
            self.target
        }
    }

    /// Shows `slot` at `height` at once, without animating.
    pub fn snap(&mut self, slot: usize, height: i32) {
        self.slot = Some(slot);
        self.height = height;
        self.target = height;
        self.full_height = height;
        self.start = None;
    }

    /// The card height to lay out for `slot` with full height `full`: the animated height
    /// while the card follows a content change, else the full one.
    pub fn laid_out(&self, slot: usize, full: i32) -> i32 {
        if self.moving() && self.slot == Some(slot) {
            self.height
        } else {
            full
        }
    }

    /// A closing card keeps its slot until the last frame.
    pub(crate) fn settled_at(&self, wanted: Option<(usize, i32)>) -> bool {
        match wanted {
            None => self.slot.is_none(),
            Some((slot, height)) => {
                self.slot == Some(slot) && self.target == height && !self.moving()
            }
        }
    }

    /// Moves towards `wanted` (slot and full card height) at `now`. Returns true while
    /// the card still moves and needs another frame.
    pub fn step(&mut self, wanted: Option<(usize, i32)>, now: Instant) -> bool {
        self.step_towards(wanted, now, animated())
    }

    /// Moves the height of a single-slot body towards `(slot, height)`, animating only
    /// when `animate` and the session allow it. True while it still moves.
    pub fn step_with(&mut self, wanted: (usize, i32), now: Instant, animate: bool) -> bool {
        self.step_towards(Some(wanted), now, animate && animated())
    }

    fn step_towards(&mut self, wanted: Option<(usize, i32)>, now: Instant, animate: bool) -> bool {
        let goal = wanted.map_or(0, |(_, height)| height);

        match wanted {
            Some((slot, height)) if self.slot != Some(slot) => {
                // A different card opens from nothing; the old one goes at once.
                self.slot = Some(slot);
                self.height = 0;
                self.retarget(height, now);
            }
            _ if goal != self.target => self.retarget(goal, now),
            _ => {}
        }

        let Some(start) = self.start else {
            return false;
        };

        let duration = duration() / stilra_os::time::scale();
        let elapsed = now.saturating_duration_since(start);

        if !animate || elapsed >= duration {
            self.finish();
            return false;
        }

        let t = elapsed.as_secs_f32() / duration.as_secs_f32();
        // Ease out cubic: fast start, gentle stop.
        let eased = 1. - (1. - t).powi(3);
        let span = (self.target - self.from) as f32;

        self.height = self.from + (span * eased).round() as i32;

        true
    }

    fn retarget(&mut self, target: i32, now: Instant) {
        if target > 0 {
            self.full_height = target;
        }

        self.from = self.height;
        self.target = target;
        self.start = Some(now);
    }

    fn finish(&mut self) {
        self.height = self.target;
        self.start = None;

        if self.target == 0 {
            self.slot = None;
        }
    }
}

/// Flows set `WM_TEST_ANIMATIONS=off`: the card then jumps to its final height.
pub fn animated() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

    if !stilra_sys::test_switch::ENABLED {
        return true;
    }

    *ON.get_or_init(|| {
        stilra_sys::test_var!("WM_TEST_ANIMATIONS").is_none_or(|value| value != "off")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(height: i32) -> Expand {
        let mut expand = Expand::default();
        expand.snap(0, height);
        expand
    }

    #[test]
    fn shrink_keeps_the_old_extent_until_it_lands() {
        let (mut expand, start) = (open(400), Instant::now());

        assert!(expand.step_with((0, 150), start, true));
        assert_eq!(
            (expand.height, expand.extent(), expand.laid_out(0, 150)),
            (400, 400, 400)
        );

        let mid = start + duration() / 2;
        assert!(expand.step_with((0, 150), mid, true));
        assert!((151..400).contains(&expand.height), "{}", expand.height);
        assert_eq!(expand.extent(), expand.height.max(150));

        let end = start + Duration::from_secs(60);
        assert!(!expand.step_with((0, 150), end, true));
        assert_eq!(
            (expand.height, expand.extent(), expand.laid_out(0, 150)),
            (150, 150, 150)
        );
    }

    #[test]
    fn grow_reserves_the_target_before_moving() {
        let (mut expand, start) = (open(100), Instant::now());

        assert!(expand.step_with((0, 300), start, true));
        assert_eq!((expand.height, expand.extent()), (100, 300));
        assert!(!expand.step_with((0, 300), start + Duration::from_secs(60), true));
        assert_eq!((expand.height, expand.full_height), (300, 300));
    }

    #[test]
    fn animations_off_jump_to_the_new_height() {
        let (mut expand, start) = (open(400), Instant::now());

        assert!(!expand.step_with((0, 150), start, false));
        assert_eq!(
            (expand.height, expand.extent(), expand.moving()),
            (150, 150, false)
        );
        assert!(!expand.step_with((0, 380), start, false));
        assert_eq!(expand.height, 380);
    }
}
