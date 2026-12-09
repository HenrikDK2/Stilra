//! `burst` mode: several commits per frame callback, as fast as buffer releases allow, like a
//! browser or game committing faster than the compositor's frame rate.
use super::Surface;
use crate::surface_mode::Mode;
use wayland_client::QueueHandle;

/// Commits per frame callback when `WM_BENCH_BURST` is unset or invalid.
const DEFAULT_BURST: u32 = 8;

impl Surface {
    /// Commit one burst for this frame callback; false outside `burst` mode.
    pub(super) fn burst_callback(&mut self, queue: &QueueHandle<Self>) -> bool {
        if self.mode != Mode::Burst {
            return false;
        }

        let burst = std::env::var("WM_BENCH_BURST")
            .ok()
            .and_then(|text| text.parse::<u32>().ok())
            .unwrap_or(DEFAULT_BURST);

        for step in 0..burst {
            self.burst_first = step == 0;
            self.frame(queue);

            if self.waiting_for_release {
                break;
            }
        }

        true
    }

    /// Only the first commit of a burst asks for the next frame callback.
    pub(super) fn burst_wants_callback(&self) -> bool {
        self.mode != Mode::Burst || self.burst_first
    }
}
