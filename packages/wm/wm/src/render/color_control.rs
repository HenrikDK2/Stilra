//! Runtime color control for the panel: brightness and night light overrides.
//!
//! The config stays the base. An override lives until the next config reload,
//! which clears it, so the config file is the source of truth after an edit.

use super::output_color::{Settings, apply};
use crate::state::State;
use std::time::Duration;
use wm_core::config::{ColorTuning, NightLight};

/// Panel request range for the night light temperature, in kelvin.
pub(crate) const KELVIN_RANGE: std::ops::RangeInclusive<u16> = 1700..=6500;

/// Smallest brightness the config and the panel accept, in percent.
pub(crate) const MIN_BRIGHTNESS: u8 = 10;

/// Temperature of a panel switch-on while the config has no night light.
const DEFAULT_KELVIN: u16 = 3400;

/// Time the temperature takes to change after a panel request.
const REQUEST_FADE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(crate) struct ColorControl {
    base: Option<Settings>,
    brightness: Option<u8>,
    /// `Some(None)` is switched off, `Some(Some(_))` always on at that temperature.
    night: Option<Option<NightLight>>,
}

impl ColorControl {
    /// Takes the config settings as the base and drops every override.
    pub(super) fn set_base(&mut self, settings: &Settings) {
        self.base = Some(settings.clone());
        self.brightness = None;
        self.night = None;
    }

    /// The tuning the output runs: config with overrides on top.
    fn tuning(&self) -> Option<ColorTuning> {
        let mut tuning = self.base.as_ref()?.tuning.clone();

        if let Some(percent) = self.brightness {
            tuning.brightness = percent;
        }

        if let Some(night) = &self.night {
            tuning.night = night.clone();
        }

        Some(tuning)
    }

    /// Brightness percent, whether night light is configured on, and its kelvin.
    pub(crate) fn report(&self) -> (u8, bool, u16) {
        let tuning = self.tuning().unwrap_or_default();
        let kelvin = tuning.night.as_ref().map_or(0, |night| night.kelvin);

        (tuning.brightness, tuning.night.is_some(), kelvin)
    }
}

impl State {
    fn retune(&mut self) {
        let Some(tuning) = self.color_control.tuning() else {
            return;
        };

        let Some(mut settings) = self.color_control.base.clone() else {
            return;
        };

        settings.tuning = tuning;
        apply(self, settings);
        self.send_color_state();
    }

    /// Panel request: SDR white scale in percent; out of range is ignored.
    pub(crate) fn set_brightness(&mut self, percent: u32) {
        let Some(percent) = u8::try_from(percent)
            .ok()
            .filter(|percent| (MIN_BRIGHTNESS..=100).contains(percent))
        else {
            return;
        };

        self.color_control.brightness = Some(percent);
        self.retune();
    }

    /// Panel request: night light on at `kelvin` (0 keeps the configured or default
    /// temperature) or off. Out of range temperatures are ignored.
    pub(crate) fn set_night_light(&mut self, on: bool, kelvin: u32) {
        if !on {
            self.color_control.night = Some(None);
            self.retune();

            return;
        }

        let configured = self
            .color_control
            .base
            .as_ref()
            .and_then(|settings| settings.tuning.night.clone());

        let kelvin = match (kelvin, &configured) {
            (0, Some(night)) => night.kelvin,
            (0, None) => DEFAULT_KELVIN,
            (kelvin, _) => match u16::try_from(kelvin) {
                Ok(kelvin) if KELVIN_RANGE.contains(&kelvin) => kelvin,
                _ => return,
            },
        };

        self.color_control.night = Some(Some(NightLight {
            kelvin,
            schedule: None,
            location: None,
            fade: configured.map_or(REQUEST_FADE, |night| night.fade),
        }));
        self.retune();
    }
}
