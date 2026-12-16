//! A drag selection held near or past the list's top or bottom scrolls the list, faster
//! the farther out the pointer goes, so the rectangle can reach rows out of view.

use stilra_sys::time::monotonic_ns;

use crate::app::App;

/// Band inside the list edges that already scrolls.
const EDGE: i32 = 24;
const STEP_NS: u64 = 16_000_000;

impl App {
    /// Pixels the list scrolls per step with the pointer at `y`, within its range.
    fn marquee_step(&self, y: i32) -> i32 {
        let list = self.layout.list.area();
        let past = if y < list.y + EDGE {
            y - (list.y + EDGE)
        } else if y >= list.bottom() - EDGE {
            y - (list.bottom() - EDGE) + 1
        } else {
            return 0;
        };
        let step = past.signum() * (past.abs() / 2).clamp(4, 48);
        let max = self
            .layout
            .list
            .max_scroll(self.list.entries.visible().len());

        (self.list.scroll + step).clamp(0, max) - self.list.scroll
    }

    pub(super) fn schedule_marquee_scroll(&mut self, y: i32) {
        let step = self.marquee_step(y);
        let Some(marquee) = self.input.marquee.as_mut() else {
            return;
        };

        if step == 0 || !marquee.active {
            marquee.scroll_due = None;
        } else {
            let scale = u64::from(stilra_os::time::scale());
            marquee
                .scroll_due
                .get_or_insert_with(|| monotonic_ns() + STEP_NS * scale);
        }
    }

    /// Scroll a step when one is due and stretch the rectangle with it.
    pub(in crate::app) fn marquee_deadline(&mut self, now: u64) -> Option<u64> {
        let due = self.input.marquee.as_ref()?.scroll_due?;

        if now >= due {
            self.input.marquee.as_mut()?.scroll_due = None;
            self.list.scroll += self.marquee_step(self.input.at.1);
            self.damage.add(self.layout.list.area());
            self.refresh_marquee();
        }

        self.input.marquee.as_ref()?.scroll_due
    }
}
