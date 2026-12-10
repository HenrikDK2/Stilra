//! Eased SDR white for panel brightness requests: the white moves to the requested value over
//! 300 ms, then is stored per monitor and signalled once through MaxFALL.
use crate::{backend::kms::plan::hdr::HdrPlan, state::State};
use stilra_display::MonitorId;

/// Time the white takes to move to the requested value.
pub(super) const EASE_NS: u64 = 300_000_000;

pub(super) struct Ease {
    pub(super) from: f64,
    pub(super) to: f64,
    pub(super) start_ns: u64,
    /// `EASE_NS` over the configured animation speed.
    pub(super) duration_ns: u64,
    /// Whole nits last handed to the renderer; `None` before the first step.
    pub(super) shown: Option<u16>,
    /// The panel brightness request that drives this ease: its percentage is stored at the end.
    pub(super) brightness: u8,
}

#[derive(Default)]
pub(crate) struct WhiteEase {
    pub(super) ease: Option<Ease>,
    /// White to put into MaxFALL once the ease ended.
    pub(super) signal: Option<u16>,
}

/// Plan time: the white the InfoFrame carries is the stored one.
pub(crate) fn plan_white(hdr: &mut HdrPlan, connector: &str) {
    let id = MonitorId::new(Some(&hdr.identity), connector);
    let state = super::super::ctl::persist::load(&id).white.map(f64::from);

    hdr.known_white(state);
}

impl State {
    /// A white ease needs the frame clock.
    pub(crate) fn white_ease_active(&self) -> bool {
        self.render.color_control.eased.ease.is_some()
    }

    /// MaxFALL white to commit once, after the ease ended.
    pub(crate) fn take_max_fall_signal(&mut self) -> Option<u16> {
        self.render.color_control.eased.signal.take()
    }

    /// Per frame at the frame time `now`: runs the ease.
    pub(crate) fn advance_white_ease(&mut self, now: u64) {
        let Some(ease) = &mut self.render.color_control.eased.ease else {
            return;
        };

        let progress = (now.saturating_sub(ease.start_ns) as f64 / ease.duration_ns as f64).min(1.);
        let nits = ease.from + (ease.to - ease.from) * progress;
        let step = nits.round().clamp(1., f64::from(u16::MAX)) as u16;
        let (shown, brightness) = (ease.shown, ease.brightness);

        // Another runtime white during the ease wins.
        if shown.is_some() && self.render.color_control.white() != shown {
            self.render.color_control.eased.ease = None;

            return;
        }

        if progress >= 1. {
            self.render.color_control.eased.ease = None;

            self.settle_brightness(brightness, step);

            return;
        }

        if shown != Some(step) {
            if let Some(ease) = &mut self.render.color_control.eased.ease {
                ease.shown = Some(step);
            }

            self.render.color_control.white = Some(step);
            self.retune();
        }
    }
}
