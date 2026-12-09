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
enum NightOverride {
    #[default]
    Configured,
    Off,
    On(NightLight),
}

#[derive(Default)]
pub(crate) struct ColorControl {
    base: Option<Settings>,
    brightness: Option<u8>,
    /// `stilra hdr white NITS`: SDR reference white over the config and the EDID.
    pub(super) white: Option<u16>,
    /// `stilra hdr gamut`: SDR gamut over the config until the next reload.
    gamut: Option<wm_core::config::SdrGamut>,
    night: NightOverride,
    pub(super) ddc: super::ddc_white::DdcWhite,
}

pub(crate) struct ColorReport {
    pub brightness: u8,
    pub kelvin: u16,
    pub scheduled: bool,
}

impl ColorControl {
    /// Takes the config settings as the base and drops every override.
    pub(super) fn set_base(&mut self, settings: &Settings) {
        self.base = Some(settings.clone());
        self.brightness = None;
        self.night = NightOverride::Configured;
    }

    /// A config reload makes the file the source of truth again.
    pub(super) fn clear_white(&mut self) {
        self.white = None;
        self.gamut = None;
    }

    /// The runtime reference white, if one is in force.
    pub(crate) fn white(&self) -> Option<u16> {
        self.white
    }

    /// The config settings the output started from or last reloaded.
    pub(crate) fn base(&self) -> Option<&Settings> {
        self.base.as_ref()
    }

    /// The base settings, to fold in a monitor reading that arrived late.
    pub(super) fn base_mut(&mut self) -> Option<&mut Settings> {
        self.base.as_mut()
    }

    /// The tuning the output runs: config with overrides on top.
    fn tuning(&self) -> Option<ColorTuning> {
        let mut tuning = self.base.as_ref()?.tuning.clone();

        if let Some(percent) = self.brightness {
            tuning.brightness = percent;
        }

        if let Some(gamut) = self.gamut {
            tuning.gamut = gamut;
        }

        tuning.night = match &self.night {
            NightOverride::Configured => tuning.night,
            NightOverride::Off => None,
            NightOverride::On(night) => Some(night.clone()),
        };

        Some(tuning)
    }

    fn night_light<'a>(&'a self, configured: Option<&'a NightLight>) -> Option<&'a NightLight> {
        match &self.night {
            NightOverride::Configured => configured,
            NightOverride::Off => None,
            NightOverride::On(night) => Some(night),
        }
    }

    /// Settings shown in the panel. Zero kelvin means night light is off.
    /// On an HDR output (`hdr`) the brightness is the SDR white as a share of `sdr_max`.
    pub(crate) fn report(&self, hdr: bool) -> ColorReport {
        let base = self.base.as_ref().map(|settings| &settings.tuning);
        let night = self.night_light(base.and_then(|tuning| tuning.night.as_ref()));
        let shown = self.base.as_ref().filter(|_| hdr).map(|settings| {
            let white = self.white.unwrap_or_else(|| settings.resolved_white().0);

            super::brightness_white::percent(settings, white)
        });

        ColorReport {
            brightness: shown.unwrap_or_else(|| {
                self.brightness
                    .unwrap_or_else(|| base.map_or(100, |tuning| tuning.brightness))
            }),
            kelvin: night.map_or(0, |night| night.kelvin),
            scheduled: night.is_some_and(|night| night.schedule.is_some()),
        }
    }
}

impl State {
    pub(super) fn retune(&mut self) {
        let Some(tuning) = self.color_control.tuning() else {
            return;
        };

        let Some(mut settings) = self.color_control.base.clone() else {
            return;
        };

        settings.tuning = tuning;

        if self.color_control.white.is_some() {
            settings.white = self.color_control.white;
        }

        apply(self, settings);
        self.send_color_state();
    }

    /// Runtime request (`stilra hdr white`): SDR reference white in nits.
    pub(crate) fn set_reference_white(&mut self, nits: u16) {
        self.color_control.white = Some(nits);
        self.trace.push(crate::trace::Event::Number(
            "runtime-white",
            u64::from(nits),
        ));
        self.retune();
    }

    /// Runtime request (`stilra hdr gamut`): SDR gamut on HDR outputs.
    pub(crate) fn set_sdr_gamut(&mut self, gamut: wm_core::config::SdrGamut) {
        self.color_control.gamut = Some(gamut);
        self.retune();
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

        // HDR: monitors lock their own brightness, so the request moves SDR white.
        if self.hdr_brightness(percent) {
            return;
        }

        self.color_control.brightness = Some(percent);
        self.retune();
    }

    /// Panel request: night light on at `kelvin` (0 keeps the configured or default
    /// temperature) or off. Out of range temperatures are ignored.
    pub(crate) fn set_night_light(&mut self, on: bool, kelvin: u32) {
        if !on {
            self.color_control.night = NightOverride::Off;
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

        self.color_control.night = NightOverride::On(NightLight {
            kelvin,
            schedule: None,
            location: None,
            fade: configured.map_or(REQUEST_FADE, |night| night.fade),
        });
        self.retune();
    }
}
