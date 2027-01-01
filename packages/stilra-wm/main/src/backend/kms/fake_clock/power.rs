//! Display power on the fake clock: the steps of `backend/kms/power.rs` without a card.
//! While off no flip or callback vblank is armed; a wake composes a full frame.

use super::Clock;
use super::Phase;
use crate::commit::dmabuf::release::DmabufReleaseStateOps as _;
use crate::render::views::frame::ViewsFrameState as _;
use crate::session::idle::blank::IdleBlankState as _;

#[cfg(feature = "unit-tests")]
mod tests;
use crate::backend::kms::power::Step;
use crate::state::State;
use crate::trace::Event;

impl Clock {
    /// Whether no frame can come; the draw stops here.
    pub(super) fn held(&mut self, state: &mut State) -> bool {
        let held =
            self.phase == Phase::Paused || self.phase == Phase::Active && self.power_gate(state);

        if held {
            state.release_without_frame();
        }

        held
    }

    /// Applies the power step before a draw; returns whether the draw stops here.
    pub(super) fn power_gate(&mut self, state: &mut State) -> bool {
        let dark = state.output_may_sleep(state.drawn_output().id);
        let settled = self.wake.is_none() && self.callback_at.is_none();
        let now = stilra_sys::time::monotonic_ns();

        match self.power.step(dark, settled, now) {
            Step::Run => false,
            Step::Hold => true,
            Step::Off => {
                self.power.powered_off(true);
                state.trace.push(Event::Number("kms-power", 0));
                true
            }
            Step::Wake => {
                self.power.woke();
                // The modeset frame is a full one, cursor included.
                self.cursor = None;
                state.dirty.add(state.drawn_area());
                state.trace.push(Event::Number("kms-power", 1));
                false
            }
        }
    }

    #[cfg(feature = "unit-tests")]
    pub(crate) fn powered_off(&self) -> bool {
        self.power.off()
    }
}
