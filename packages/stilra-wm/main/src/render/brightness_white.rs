//! Panel brightness on an HDR output.
//!
//! Monitors lock their own brightness in HDR mode, so the panel slider and the brightness
//! keys drive the SDR white instead: `white = sdr_max x percent / 100` (`sdr_max` is the top
//! of the monitor's luminance model, so 100 % is the monitor's brightest SDR white and the
//! DDC-derived first white is the monitor's own setting expressed in percent). A request
//! eases the white over 300 ms from wherever it is, like the DDC white, and cancels a running
//! DDC read or ease; the next request restarts the ease, so a drag is one continuous ease.
//! Once it ends, the value is stored per monitor (white and percentage) and the MaxFALL
//! signal is raised once. The stored white then wins over DDC.
use super::{
    color_control::MIN_BRIGHTNESS,
    hdr_white::Settings,
    white_ease::{EASE_NS, Ease},
};

use crate::{state::State, trace::Event};
use stilra_display::Range;

fn range(settings: &Settings) -> Range {
    settings
        .monitor
        .range
        .unwrap_or_else(|| Range::fallback(settings.frame_average))
}

/// Brightness the panel shows for the SDR white `white` nits: the share of `sdr_max` the
/// configured brightness leaves.
pub(super) fn percent(settings: &Settings, white: u16) -> u8 {
    let shown = f64::from(white) * f64::from(settings.tuning.brightness) / 100.;
    let share = (100. * shown / range(settings).max).round();

    share.clamp(f64::from(MIN_BRIGHTNESS), 100.) as u8
}

impl State {
    /// Panel request on an HDR output; `false` when the output is SDR.
    pub(super) fn hdr_brightness(&mut self, percent: u8) -> bool {
        if self.render.output_color.is_none() {
            return false;
        }

        let running = self.render.color_control.white();
        let Some(base) = self.render.color_control.base_mut() else {
            return false;
        };

        let config = f64::from(base.tuning.brightness.max(1));
        let to = (range(base).max * f64::from(percent) / config)
            .round()
            .clamp(1., f64::from(u16::MAX));
        let from = running.map_or_else(|| f64::from(base.resolved_white().0), f64::from);

        // The request is the monitor's state from now on: DDC no longer sets the first white.
        base.monitor.state.white = Some(to as u16);
        base.monitor.state.brightness = Some(percent);
        self.render.color_control.monitor.eased.ease = Some(Ease {
            from,
            to,
            start_ns: stilra_sys::time::monotonic_ns(),
            duration_ns: self.render.anim.speed_scaled_ns(EASE_NS),
            shown: None,
            brightness: percent,
        });

        true
    }

    /// The brightness ease ended at `white` nits: keep it, store it, signal MaxFALL once.
    pub(super) fn settle_brightness(&mut self, percent: u8, white: u16) {
        self.render.color_control.monitor.white = Some(white);
        self.retune();
        self.render.color_control.monitor.eased.signal = Some(white);
        self.trace
            .push(Event::Number("brightness-white", u64::from(white)));
        stilra_log::info!(
            "hdr",
            "MaxFALL signal {white} nits after brightness {percent} %"
        );

        let Some(id) = self
            .render
            .color_control
            .base()
            .and_then(|base| base.monitor.id.clone())
        else {
            return;
        };

        if let Err(error) = super::super::ctl::persist::update(&id, |state| {
            state.white = Some(white);
            state.brightness = Some(percent);
        }) {
            stilra_log::warn!("monitor", "cannot store the brightness: {error}");
        }
    }
}
