//! Display power on the fake clock: the steps of `backend/kms/power.rs` without a card.
//! While off no flip or callback vblank is armed; a wake composes a full frame.

use super::Clock;
use wm_commit_dmabuf::release::DmabufReleaseStateOps as _;
use wm_kms_api::phase::Phase;
use wm_ops_base::idle::blank::IdleBlankState as _;
use wm_render::views::frame::ViewsFrameState as _;

use wm_backend_kms::power::Step;
use wm_state::State;
use wm_trace_model::Event;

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
    pub fn power_gate(&mut self, state: &mut State) -> bool {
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
    pub fn powered_off(&self) -> bool {
        self.power.off()
    }
}
