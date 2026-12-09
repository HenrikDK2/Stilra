//! Output settings and the SDR white they resolve to on an HDR output.
use stilra_color::{ColorDescription, Primaries, Transfer};
use stilra_display::WhiteSource;
use wm_core::config::{ColorTuning, SdrGamut};

/// Output settings from the config and the display.
#[derive(Clone)]
pub(crate) struct Settings {
    /// Configured `reference-white`; `None` is `auto`.
    pub white: Option<u16>,
    /// EDID desired maximum frame-average luminance, the `auto` white source.
    pub frame_average: Option<f64>,
    pub peak: Option<f64>,
    pub min: Option<f64>,
    /// EDID red, green, blue and white chromaticity of the panel.
    pub edid_primaries: Option<stilra_display::Primaries>,
    pub tuning: ColorTuning,
}

/// Panel chromaticity and frame-average of `$XDG_CONFIG_HOME/stilra/fixture.edid`:
/// stands in for a display on the headless and nested backends, read by journeys.
pub(crate) fn fixture_edid() -> (Option<stilra_display::Primaries>, Option<f64>) {
    let path = std::env::var_os("XDG_CONFIG_HOME")
        .map(|home| std::path::PathBuf::from(home).join("stilra/fixture.edid"));
    let bytes = path.and_then(|path| std::fs::read(path).ok());

    match bytes.as_deref().map(stilra_display::parse) {
        Some(Ok(caps)) => (
            caps.primaries.map(|field| field.value),
            caps.hdr.frame_average_nits.map(|field| field.value),
        ),
        _ => (None, None),
    }
}

/// Why SDR content is not mapped onto the panel gamut.
pub(crate) type GamutFallback = &'static str;

impl Settings {
    /// Panel gamut for SDR content, or why the colorimetric sRGB path is in force.
    /// An ICC profile describes the real panel and takes precedence.
    pub(crate) fn native_gamut(&self) -> Result<[[f32; 2]; 4], GamutFallback> {
        if self.tuning.gamut == SdrGamut::Srgb {
            return Err("config");
        }

        if self.tuning.icc.is_some() {
            return Err("icc profile");
        }

        let primaries = self.edid_primaries.as_ref().ok_or("no edid primaries")?;

        stilra_display::native_gamut(primaries)
    }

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
