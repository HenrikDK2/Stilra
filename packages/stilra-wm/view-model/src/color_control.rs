//! Brightness and night light overrides over the config, and the share of the monitor's
//! brightest SDR white they report.

use crate::hdr_white::Settings;
use stilra_display::Range;
use wm_settings::config::NightLight;

/// Panel request range for the night light temperature, in kelvin.
pub const KELVIN_RANGE: std::ops::RangeInclusive<u16> = 1700..=6500;

/// Smallest brightness the config and the panel accept, in percent.
pub const MIN_BRIGHTNESS: u8 = 10;

#[derive(Default)]
pub enum NightOverride {
    #[default]
    Configured,
    Off,
    On(NightLight),
}

#[derive(Default)]
pub struct ColorControl {
    /// Brightness of SDR outputs.
    pub brightness: Option<u8>,
    pub night: NightOverride,
    pub monitor: MonitorColor,
}

/// What each monitor has for itself; the overrides above hold for all of them.
#[derive(Default)]
pub struct MonitorColor {
    base: Option<Settings>,
    /// Runtime SDR reference white (brightness ease) over the config and the EDID.
    pub white: Option<u16>,
    pub eased: super::white_ease::WhiteEase,
}

pub struct ColorReport {
    pub brightness: u8,
    pub kelvin: u16,
    pub scheduled: bool,
}

impl ColorControl {
    /// Takes the config settings as the base of the monitor.
    pub fn set_base(&mut self, settings: &Settings) {
        self.monitor.base = Some(settings.clone());
    }

    /// The config decides again.
    pub fn drop_overrides(&mut self) {
        self.brightness = None;
        self.night = NightOverride::Configured;
    }

    /// `settings` with the overrides in force, for a monitor in `hdr` or not.
    pub fn overriding(&self, mut settings: Settings, hdr: bool) -> Settings {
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
    pub fn clear_white(&mut self) {
        self.monitor.white = None;
        self.monitor.eased = Default::default();
    }

    /// The runtime reference white, if one is in force.
    pub fn white(&self) -> Option<u16> {
        self.monitor.white
    }

    /// The config settings the output started from or last reloaded.
    pub fn base(&self) -> Option<&Settings> {
        self.monitor.base.as_ref()
    }

    /// The base settings, to fold in a monitor reading that arrived late.
    pub fn base_mut(&mut self) -> Option<&mut Settings> {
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
    pub fn report_monitor(&self, monitor: &MonitorColor, hdr: bool) -> ColorReport {
        let base = monitor.base.as_ref().map(|settings| &settings.tuning);
        let night = self.night_light(base.and_then(|tuning| tuning.night.as_ref()));
        let shown = monitor.base.as_ref().filter(|_| hdr).map(|settings| {
            let white = monitor.white.unwrap_or_else(|| settings.resolved_white().0);

            percent(settings, white)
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

    /// The report of the monitor the control currently holds.
    #[must_use]
    pub fn report(&self, hdr: bool) -> ColorReport {
        self.report_monitor(&self.monitor, hdr)
    }
}

/// The SDR white range of the monitor behind `settings`.
#[must_use]
pub fn range(settings: &Settings) -> Range {
    settings
        .monitor
        .range
        .unwrap_or_else(|| Range::fallback(settings.frame_average))
}

/// Brightness the panel shows for the SDR white `white` nits: the share of `sdr_max` the
/// configured brightness leaves.
#[must_use]
pub fn percent(settings: &Settings, white: u16) -> u8 {
    let shown = f64::from(white) * f64::from(settings.tuning.brightness) / 100.;
    let share = (100. * shown / range(settings).max).round();

    share.clamp(f64::from(MIN_BRIGHTNESS), 100.) as u8
}
