//! Dock preview State-level coordination (per-screen logic lives in `panel-render`).

use crate::State;
#[cfg(test)]
pub use panel_rail::previews::Previews;

mod events;

impl State {
    /// Steps every preview scroll animation to `now`; the monotonic time the next frame is due,
    /// or `None` when every scroll is at rest so the loop sleeps.
    pub fn preview_scroll_deadline(&mut self, now: u64) -> Option<u64> {
        let mut next = None;

        for (_, screen) in self.screens.iter_mut() {
            let Some(previews) = screen.previews.as_mut().filter(|p| p.scrolling_active()) else {
                continue;
            };

            let (moved, more) = previews.scroll_tick(now);

            if moved {
                screen.dirty_previews();
            }

            if more {
                next = Some(now + stilra_app::SCROLL_FRAME_NS);
            }
        }

        next
    }
}
