//! Runtime color control for the panel: brightness and night light overrides.
//!
//! The config stays the base. An override lives until the next config reload,
//! which clears it, so the config file is the source of truth after an edit.

use super::output_color::{Settings, apply};
use crate::state::State;
use std::time::Duration;
use wm_core::config::NightLight;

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
    /// Brightness of SDR outputs.
    brightness: Option<u8>,
    night: NightOverride,
    pub(super) monitor: MonitorColor,
}

/// What each monitor has for itself; the overrides above hold for all of them.
#[derive(Default)]
pub(crate) struct MonitorColor {
    base: Option<Settings>,
    /// Runtime SDR reference white (brightness ease) over the config and the EDID.
    pub(super) white: Option<u16>,
    pub(super) eased: super::white_ease::WhiteEase,
}

pub(crate) struct ColorReport {
    pub brightness: u8,
    pub kelvin: u16,
    pub scheduled: bool,
}

impl ColorControl {
    /// Takes the config settings as the base of the monitor.
    pub(super) fn set_base(&mut self, settings: &Settings) {
        self.monitor.base = Some(settings.clone());
    }

    /// The config decides again.
    pub(super) fn drop_overrides(&mut self) {
        self.brightness = None;
        self.night = NightOverride::Configured;
    }

    /// `settings` with the overrides in force, for a monitor in `hdr` or not.
    pub(super) fn overriding(&self, mut settings: Settings, hdr: bool) -> Settings {
        let tuning = &mut settings.tuning;

        if let Some(percent) = self.brightness.filter(|_| !hdr) {
            tuning.brightness = percent;
        }

        match &self.night {
            NightOverride::Configured => {}
            NightOverride::Off => tuning.night = None,
            NightOverride::On(night) => tuning.night = Some(night.clone()),
        }

        settings
    }

    /// A config reload makes the file the source of truth again.
    pub(super) fn clear_white(&mut self) {
        self.monitor.white = None;
        self.monitor.eased = Default::default();
    }

    /// The runtime reference white, if one is in force.
    pub(crate) fn white(&self) -> Option<u16> {
        self.monitor.white
    }

    /// The config settings the output started from or last reloaded.
    pub(crate) fn base(&self) -> Option<&Settings> {
        self.monitor.base.as_ref()
    }

    /// The base settings, to fold in a monitor reading that arrived late.
    pub(super) fn base_mut(&mut self) -> Option<&mut Settings> {
        self.monitor.base.as_mut()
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
    pub(super) fn report_monitor(&self, monitor: &MonitorColor, hdr: bool) -> ColorReport {
        let base = monitor.base.as_ref().map(|settings| &settings.tuning);
        let night = self.night_light(base.and_then(|tuning| tuning.night.as_ref()));
        let shown = monitor.base.as_ref().filter(|_| hdr).map(|settings| {
            let white = monitor.white.unwrap_or_else(|| settings.resolved_white().0);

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

    #[cfg(feature = "unit-tests")]
    pub(crate) fn report(&self, hdr: bool) -> ColorReport {
        self.report_monitor(&self.monitor, hdr)
    }
}

impl State {
    /// Panel color events are global. Use the same primary monitor during every view's turn.
    pub(crate) fn panel_color_report(&self) -> ColorReport {
        let index = self.displays.monitors.primary(&self.outputs);
        let primary = &self.outputs[index];
        let (monitor, hdr) = self.views.monitor_color(primary.id, &self.render);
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
        let Some(base) = control.monitor.base.clone() else {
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

        self.render.color_control.night = NightOverride::On(NightLight {
            kelvin,
            schedule: None,
            location: None,
            fade: configured.map_or(REQUEST_FADE, |night| night.fade),
        });
        self.every_view(Self::retune);
    }
}
