//! Eased SDR white for panel brightness requests: the white moves to the requested value over
//! 300 ms, then is stored per monitor and signalled once through MaxFALL.
use crate::brightness_white::BrightnessWhiteState;
use crate::color_control::retune;
use wm_render::views::ViewsState as _;
use wm_state::State;
pub use wm_view_model::white_ease::{EASE_NS, Ease};

/// White ease behaviour of the compositor.
pub trait WhiteEaseState {
    /// MaxFALL white to commit once, after the ease ended.
    fn take_max_fall_signal(&mut self) -> Option<u16>;
    /// Per frame at the frame time `now`: runs the ease of every monitor.
    fn advance_white_ease(&mut self, now: u64);
    fn advance_ease(&mut self, now: u64);
}

impl WhiteEaseState for State {
    #[inline]
    fn take_max_fall_signal(&mut self) -> Option<u16> {
        self.render.color_control.monitor.eased.signal.take()
    }

    fn advance_white_ease(&mut self, now: u64) {
        if self.white_ease_active() {
            self.every_view(|state| state.advance_ease(now));
        }
    }

    fn advance_ease(&mut self, now: u64) {
        let Some(ease) = &mut self.render.color_control.monitor.eased.ease else {
            return;
        };

        let progress = (now.saturating_sub(ease.start_ns) as f64 / ease.duration_ns as f64).min(1.);
        let nits = ease.from + (ease.to - ease.from) * progress;
        let step = nits.round().clamp(1., f64::from(u16::MAX)) as u16;
        let (shown, brightness) = (ease.shown, ease.brightness);

        // Another runtime white during the ease wins.
        if shown.is_some() && self.render.color_control.white() != shown {
            self.render.color_control.monitor.eased.ease = None;

            return;
        }

        if progress >= 1. {
            self.render.color_control.monitor.eased.ease = None;

            self.settle_brightness(brightness, step);

            return;
        }

        if shown != Some(step) {
            if let Some(ease) = &mut self.render.color_control.monitor.eased.ease {
                ease.shown = Some(step);
            }

            self.render.color_control.monitor.white = Some(step);
            retune(self);
        }
    }
}
