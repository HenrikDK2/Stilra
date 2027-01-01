//! Arranging when the focus indicator appears, hides or changes style.

use crate::render::animation::indicator::AnimationIndicatorState as _;
use crate::state::State;
use crate::window_management::arrange::ArrangeState as _;
use wm_core::config::FocusIndicator;

/// Focus indicator changes that move client geometry.
pub(crate) trait IndicatorArrangeState {
    /// The hold timer fired.
    fn expire_indicator(&mut self);
    /// Tracks the WM modifier from the depressed modifier mask.
    fn indicator_modifiers(&mut self, depressed: u32);
    /// Applies configuration at startup and on reload.
    fn configure_indicator(&mut self, config: FocusIndicator);
}

impl IndicatorArrangeState for State {
    fn expire_indicator(&mut self) {
        if self.indicator_expired() {
            self.arrange();
        }
    }

    fn indicator_modifiers(&mut self, depressed: u32) {
        if self.indicator_held(depressed) {
            self.arrange();
        }
    }

    fn configure_indicator(&mut self, config: FocusIndicator) {
        if self.indicator_configured(config) {
            self.arrange();
        }
    }
}
