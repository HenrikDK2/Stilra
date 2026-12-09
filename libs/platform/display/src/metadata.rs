//! User overrides and Linux DRM HDR output metadata encoding.
use super::*;

#[derive(Clone, Copy, Debug)]
pub enum VrrPolicy {
    Off,
    Fullscreen,
    Always,
}

/// User-configured values that replace decoded capabilities.
#[derive(Default, Debug)]
pub struct Overrides {
    pub peak_nits: Option<f64>,
    pub min_nits: Option<f64>,
    pub reference_white_nits: Option<f64>,
    pub vrr_policy: Option<VrrPolicy>,
    /// Send MaxCLL and MaxFALL as 0 (unknown) instead of the average.
    pub unknown_light_levels: bool,
    /// `hdr-metadata = content`: MaxCLL is the peak and MaxFALL the SDR white.
    /// Neither flag set is `average`, the default (as KWin).
    pub content_light_levels: bool,
}

impl Capabilities {
    /// CTA peak luminance, else DisplayID 10% or full-screen luminance.
    pub fn peak_nits(&self) -> Option<Field<f64>> {
        self.hdr.peak_nits.clone().or_else(|| {
            self.displayid_luminance.as_ref().and_then(|luminance| {
                luminance
                    .value
                    .peak_nits
                    .or(luminance.value.full_nits)
                    .map(|nits| luminance.source.field(nits))
            })
        })
    }

    /// CTA minimum luminance, else DisplayID minimum luminance.
    pub fn min_nits(&self) -> Option<Field<f64>> {
        self.hdr.min_nits.clone().or_else(|| {
            self.displayid_luminance.as_ref().and_then(|luminance| {
                luminance
                    .value
                    .min_nits
                    .map(|nits| luminance.source.field(nits))
            })
        })
    }

    /// SDR white for HDR output: the override, else the EDID desired maximum
    /// frame-average luminance clamped to 200-500 nits, else 200 nits.
    pub fn reference_white(&self) -> (f64, WhiteSource) {
        resolve_reference_white(
            self.reference_white_nits.as_ref().map(|nits| nits.value),
            self.hdr.frame_average_nits.as_ref().map(|nits| nits.value),
        )
    }

    /// Validates `values` against each other and the decoded luminance, then
    /// stores every set value with [`Source::Override`]. Nothing changes on error.
    pub fn apply(&mut self, values: &Overrides) -> Result<(), Error> {
        self.validate_overrides(values)?;

        let source = Source::Override;

        if let Some(nits) = values.peak_nits {
            self.hdr.peak_nits = Some(source.field(nits))
        }

        if let Some(nits) = values.min_nits {
            self.hdr.min_nits = Some(source.field(nits))
        }

        if let Some(nits) = values.reference_white_nits {
            self.reference_white_nits = Some(source.field(nits))
        }

        if let Some(policy) = values.vrr_policy {
            self.vrr_policy = Some(source.field(policy))
        }

        Ok(())
    }

    fn validate_overrides(&self, values: &Overrides) -> Result<(), Error> {
        let luminances = [
            values.peak_nits,
            values.min_nits,
            values.reference_white_nits,
        ];

        for nits in luminances.into_iter().flatten() {
            if !nits.is_finite() || nits < 0. {
                return Err("invalid luminance override");
            }
        }

        if values.peak_nits == Some(0.) || values.reference_white_nits == Some(0.) {
            return Err("peak and reference white must be positive");
        }

        let peak = values
            .peak_nits
            .or_else(|| self.peak_nits().map(|nits| nits.value));
        let min = values
            .min_nits
            .or_else(|| self.min_nits().map(|nits| nits.value));
        if is_inverted(peak, min) {
            return Err("minimum exceeds peak");
        }

        Ok(())
    }
}

/// SDR white when neither the config nor the EDID gives one.
pub const DEFAULT_WHITE_NITS: f64 = 200.;
/// Floor of the EDID-derived value (KWin's default SDR brightness).
pub const MIN_AUTO_WHITE_NITS: f64 = 200.;
/// Ceiling of the EDID-derived value.
pub const MAX_AUTO_WHITE_NITS: f64 = 500.;

/// Where a resolved SDR white came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhiteSource {
    Config,
    /// Remembered per monitor.
    State,
    /// Derived from the monitor's own brightness setting.
    Ddc,
    Edid,
    Default,
}

impl WhiteSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Config => "config",
            Self::State => "state",
            Self::Ddc => "ddc",
            Self::Edid => "edid",
            Self::Default => "default",
        }
    }
}

/// `configured`, else `frame_average` clamped to 200-500 nits, else 200 nits.
pub fn resolve_reference_white(
    configured: Option<f64>,
    frame_average: Option<f64>,
) -> (f64, WhiteSource) {
    resolve_white(&crate::WhiteInputs {
        configured,
        frame_average,
        ..crate::WhiteInputs::default()
    })
}

/// Precedence: config, remembered state, EDID estimate, default. The DDC estimate is
/// no default source: a monitor-side brightness change must not move the white.
pub fn resolve_white(inputs: &crate::WhiteInputs) -> (f64, WhiteSource) {
    let valid = |nits: &f64| nits.is_finite() && *nits > 0.;

    for (nits, source) in [
        (inputs.configured, WhiteSource::Config),
        (inputs.state, WhiteSource::State),
    ] {
        if let Some(nits) = nits.filter(valid) {
            return (nits, source);
        }
    }

    match inputs.frame_average.filter(valid) {
        Some(nits) => (
            nits.clamp(MIN_AUTO_WHITE_NITS, MAX_AUTO_WHITE_NITS),
            WhiteSource::Edid,
        ),
        None => (DEFAULT_WHITE_NITS, WhiteSource::Default),
    }
}

/// True when both bounds are known and the minimum exceeds the maximum.
fn is_inverted(max: Option<f64>, min: Option<f64>) -> bool {
    max.zip(min).is_some_and(|(max, min)| max < min)
}

/// EOTF codes of the CTA-861.3 HDR static metadata InfoFrame.
#[derive(Clone, Copy, Debug)]
#[repr(u8)]
pub enum Eotf {
    Sdr = 0,
    HdrGamma = 1,
    Pq = 2,
    Hlg = 3,
}

/// Omitted mastering values use the output's effective capabilities.
/// Content light levels are in nits. Zero denotes unknown.
#[derive(Debug, Default)]
pub struct Mastering {
    pub primaries: Option<Primaries>,
    pub max_nits: Option<f64>,
    pub min_nits: Option<f64>,
    pub max_cll: u16,
    pub max_fall: u16,
}

// `struct hdr_output_metadata` from Linux `drm_mode.h`: a `u32` metadata type
// (0, static metadata type 1), then `struct hdr_metadata_infoframe`.
const HDR_OUTPUT_METADATA_LEN: usize = 32;
const INFOFRAME_EOTF: usize = 4;
/// Primaries, white point, mastering luminance, max CLL and max FALL as `u16`s.
const INFOFRAME_WORDS: std::ops::Range<usize> = 6..30;

/// Static descriptor bit 0: static metadata type 1 supported.
const STATIC_METADATA_TYPE1: u8 = 0x01;

// InfoFrame units: chromaticity in 0.00002, minimum luminance in 0.0001 nits.
const CHROMATICITY_SCALE: f64 = 50000.;
const MIN_LUMINANCE_SCALE: f64 = 10000.;
const MAX_U16: f64 = 65535.;

/// Native-endian Linux DRM hdr_output_metadata with zeroed ABI padding.
pub fn hdr_output_metadata(
    capabilities: &Capabilities,
    eotf: Eotf,
    mastering: &Mastering,
) -> Result<[u8; HDR_OUTPUT_METADATA_LEN], Error> {
    let static_metadata = capabilities
        .hdr
        .static_descriptors
        .as_ref()
        .is_some_and(|descriptors| descriptors.value & STATIC_METADATA_TYPE1 != 0);
    if !capabilities.hdr.supports(eotf as u8) || !static_metadata {
        return Err("unsupported static metadata or EOTF");
    }

    let primaries = mastering
        .primaries
        .or_else(|| capabilities.primaries.as_ref().map(|field| field.value))
        .ok_or("missing mastering primaries")?;

    let mut blob = [0; HDR_OUTPUT_METADATA_LEN];
    blob[INFOFRAME_EOTF] = eotf as u8;

    let mut writer = WordWriter {
        words: blob[INFOFRAME_WORDS].as_chunks_mut::<2>().0.iter_mut(),
    };

    for [x, y] in primaries {
        writer.put(x, CHROMATICITY_SCALE, 1.)?;
        writer.put(y, CHROMATICITY_SCALE, 1.)?
    }

    let max_nits = mastering
        .max_nits
        .or_else(|| capabilities.peak_nits().map(|field| field.value));
    let min_nits = mastering
        .min_nits
        .or_else(|| capabilities.min_nits().map(|field| field.value));
    if is_inverted(max_nits, min_nits) {
        return Err("inverted mastering luminance range");
    }

    writer.put(max_nits.unwrap_or(0.), 1., MAX_U16)?;
    writer.put(
        min_nits.unwrap_or(0.),
        MIN_LUMINANCE_SCALE,
        MAX_U16 / MIN_LUMINANCE_SCALE,
    )?;
    writer.put(f64::from(mastering.max_cll), 1., MAX_U16)?;
    writer.put(f64::from(mastering.max_fall), 1., MAX_U16)?;

    Ok(blob)
}

/// Writes consecutive native-endian `u16` InfoFrame fields.
struct WordWriter<'a> {
    words: std::slice::IterMut<'a, [u8; 2]>,
}

impl WordWriter<'_> {
    /// Stores `value * scale` rounded, after checking `value` lies in `0..=limit`.
    fn put(&mut self, value: f64, scale: f64, limit: f64) -> Result<(), Error> {
        if !(0.0..=limit).contains(&value) {
            return Err("metadata field out of range");
        }

        let encoded = (value * scale).round() as u16;
        let word = self.words.next().ok_or("metadata payload overflow")?;
        *word = encoded.to_ne_bytes();

        Ok(())
    }
}
