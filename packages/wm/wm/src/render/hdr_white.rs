//! Output settings and the SDR white they resolve to on an HDR output.
use stilra_color::{ColorDescription, Primaries, Transfer};
use stilra_display::WhiteSource;
use wm_core::config::ColorTuning;

/// Output settings from the config and the display.
#[derive(Clone)]
pub(crate) struct Settings {
    /// Configured `reference-white`; `None` is `auto`.
    pub white: Option<u16>,
    /// EDID desired maximum frame-average luminance, the `auto` white source.
    pub frame_average: Option<f64>,
    pub peak: Option<f64>,
    pub min: Option<f64>,
    pub tuning: ColorTuning,
}

impl Settings {
    /// SDR white before the brightness percentage: config, else the EDID, else 300 nits.
    pub(crate) fn resolved_white(&self) -> (u16, WhiteSource) {
        let (nits, source) =
            stilra_display::resolve_reference_white(self.white.map(f64::from), self.frame_average);

        (nits.round().clamp(1., f64::from(u16::MAX)) as u16, source)
    }
}

/// Reference white after the brightness percentage; HDR content ignores it.
fn effective_white(settings: &Settings) -> u16 {
    let nits = u32::from(settings.resolved_white().0) * u32::from(settings.tuning.brightness);

    (nits / 100).max(1) as u16
}

pub(super) fn description(settings: &Settings) -> ColorDescription {
    let Settings { peak, min, .. } = settings;
    let peak = peak
        .map(|p| p as f32)
        .filter(|p| p.is_finite() && *p > 0.)
        .unwrap_or(1000.);
    let min = min.unwrap_or(0.005) as f32;

    ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        luminance: stilra_color::Luminance {
            reference_white: effective_white(settings).into(),
            max: peak,
            min: if min < peak { min } else { 0. },
            ..ColorDescription::default().luminance
        },
        mastering: None,
    }
}
