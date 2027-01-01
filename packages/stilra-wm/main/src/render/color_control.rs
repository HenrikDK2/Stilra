//! Runtime color control for the panel: brightness and night light overrides.
//!
//! The config stays the base. An override lives until the next config reload,
//! which clears it, so the config file is the source of truth after an edit.

use super::output_color::apply;
use crate::state::State;
use crate::{prelude::*, render::brightness_white::BrightnessWhiteState};
pub(crate) use wm_view_model::color_control::{
    ColorControl, ColorReport, KELVIN_RANGE, MIN_BRIGHTNESS, NightOverride,
};

/// Temperature of a panel switch-on while the config has no night light.
const DEFAULT_KELVIN: u16 = 3400;

/// Time the temperature takes to change after a panel request.
const REQUEST_FADE: std::time::Duration = std::time::Duration::from_secs(1);

impl State {
    /// Panel color events are global. Use the same primary monitor during every view's turn.
    pub(crate) fn panel_color_report(&self) -> ColorReport {
        let index = self.displays.monitors.primary(&self.outputs);
        let primary = &self.outputs[index];
        let (monitor, hdr) = self.views.monitor_color(
            primary.id,
            &self.render.color_control.monitor,
            self.render.output_color.is_some(),
        );
        let hdr = self.hdr.per_output.map_or(hdr, |_| primary.hdr);
        self.render.color_control.report_monitor(monitor, hdr)
    }

    /// Starts the colours of a display that was away for a while with `start`. Brightness and
    /// night light stay as the panel set them, the HDR white only for the `same` monitor.
    pub(crate) fn keeping_colors(&mut self, same: bool, start: impl FnOnce(&mut Self)) {
        let control = &mut self.render.color_control;
        let brightness = control.brightness;
        let night = std::mem::take(&mut control.night);
        let white = control.monitor.white.filter(|_| same);
        start(self);

        let control = &mut self.render.color_control;
        control.brightness = brightness;
        control.night = night;
        control.monitor.white = white;
        self.retune();
    }

    pub(super) fn retune(&mut self) {
        let control = &self.render.color_control;
        let Some(base) = control.base().cloned() else {
            return;
        };

        let mut settings = control.overriding(base, self.render.output_color.is_some());

        if control.monitor.white.is_some() {
            settings.white = control.monitor.white;
        }

        apply(self, settings, true);
        self.send_color_state();
    }

    /// Runtime SDR reference white in nits.
    #[cfg(feature = "unit-tests")]
    pub(crate) fn set_reference_white(&mut self, nits: u16) {
        self.trace.push(crate::trace::Event::Number(
            "runtime-white",
            u64::from(nits),
        ));
        self.every_view(|state| {
            let monitor = &mut state.render.color_control.monitor;
            monitor.white = Some(nits);
            monitor.eased = Default::default();
            state.retune();
        });
    }

    /// Panel request: SDR white scale in percent; out of range is ignored.
    pub(crate) fn set_brightness(&mut self, percent: u32) {
        let Some(percent) = u8::try_from(percent)
            .ok()
            .filter(|percent| (MIN_BRIGHTNESS..=100).contains(percent))
        else {
            return;
        };

        self.trace.push(crate::trace::Event::Number(
            "panel-brightness",
            u64::from(percent),
        ));

        self.every_view(|state| {
            // HDR: monitors lock their own brightness, so the request moves SDR white.
            if !state.hdr_brightness(percent) {
                state.render.color_control.brightness = Some(percent);
                state.retune();
            }
        });
    }

    /// Panel request: night light on at `kelvin` (0 keeps the configured or default
    /// temperature) or off. Out of range temperatures are ignored.
    pub(crate) fn set_night_light(&mut self, on: bool, kelvin: u32) {
        if !on {
            self.render.color_control.night = NightOverride::Off;
            self.every_view(Self::retune);

            return;
        }

        let configured = self
            .render
            .color_control
            .base()
            .and_then(|settings| settings.tuning.night.clone());

        let kelvin = match (kelvin, &configured) {
            (0, Some(night)) => night.kelvin,
            (0, None) => DEFAULT_KELVIN,
            (kelvin, _) => match u16::try_from(kelvin) {
                Ok(kelvin) if KELVIN_RANGE.contains(&kelvin) => kelvin,
                _ => return,
            },
        };

        self.render.color_control.night = NightOverride::On(wm_core::config::NightLight {
            kelvin,
            schedule: None,
            location: None,
            fade: configured.map_or(REQUEST_FADE, |night| night.fade),
        });
        self.every_view(Self::retune);
    }
}
