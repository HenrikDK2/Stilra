//! Luminance model: SDR white from the monitor's own brightness setting.
//!
//! `white = sdr_min + (ddc / max) x (sdr_max - sdr_min)`. The SDR range comes from a small
//! built-in table keyed by monitor identity, else the DisplayID full-screen luminance, else
//! the EDID frame-average luminance, else 300 nits; the minimum is 15 % of the maximum
//! unless the table row says otherwise.
use crate::Capabilities;

/// SDR white range of an unknown monitor without any luminance field.
pub const DEFAULT_SDR_MAX_NITS: f64 = 300.;
/// Share of the maximum a generic monitor shows at brightness 0.
pub const GENERIC_MIN_FRACTION: f64 = 0.15;

/// One monitor the table knows. Rows say how the numbers were obtained in `basis`.
#[derive(Debug, PartialEq)]
pub struct Row {
    /// EDID manufacturer id.
    pub manufacturer: &'static str,
    /// EDID product code; `None` matches any.
    pub product: Option<u16>,
    /// The EDID monitor name starts with this; `None` matches any.
    pub name: Option<&'static str>,
    /// Short name shown in reports.
    pub label: &'static str,
    /// SDR white at DDC brightness 100 %, nits.
    pub sdr_max: f64,
    /// SDR white at DDC brightness 0 %, nits.
    pub sdr_min: f64,
    /// Where the numbers come from: `published, unmeasured` until `hdr compare` measured them.
    pub basis: &'static str,
    /// `content` or `none`: how the infoframe light levels should be sent. Unused yet.
    pub metadata_policy: Option<&'static str>,
    /// Tone-curve trim found by measurement. Unused yet.
    pub tone_trim: Option<f32>,
}

/// Monitors with a known SDR brightness range.
pub const TABLE: &[Row] = &[Row {
    manufacturer: "SAM",
    product: None,
    name: Some("C49G95T"),
    label: "Samsung Odyssey G9 C49G95T",
    sdr_max: 350.,
    sdr_min: 60.,
    basis: "published, unmeasured",
    metadata_policy: None,
    tone_trim: None,
}];

/// Table row of the monitor with EDID `caps`.
pub fn lookup(caps: &Capabilities) -> Option<&'static Row> {
    let manufacturer = caps.manufacturer.as_ref()?.value.as_str();
    let product = caps.product.as_ref().map(|field| field.value);
    let name = caps.name.as_ref().map(|field| field.value.as_str());

    TABLE.iter().find(|row| {
        row.manufacturer == manufacturer
            && row.product.is_none_or(|code| Some(code) == product)
            && row
                .name
                .is_none_or(|prefix| name.is_some_and(|name| name.starts_with(prefix)))
    })
}

/// Where the range of a monitor came from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RangeSource {
    Table(&'static str),
    DisplayId,
    FrameAverage,
    Default,
}

/// SDR white at brightness 0 % and 100 %, in nits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub min: f64,
    pub max: f64,
    pub source: RangeSource,
}

impl Range {
    fn generic(max: f64, source: RangeSource) -> Self {
        Self {
            min: max * GENERIC_MIN_FRACTION,
            max,
            source,
        }
    }

    /// Range of a monitor without a known EDID: its frame-average luminance, else 300 nits.
    pub fn fallback(frame_average: Option<f64>) -> Self {
        match frame_average.filter(|nits| nits.is_finite() && *nits > 0.) {
            Some(nits) => Self::generic(nits, RangeSource::FrameAverage),
            None => Self::generic(DEFAULT_SDR_MAX_NITS, RangeSource::Default),
        }
    }

    /// Range of the monitor with EDID `caps`: table, DisplayID full-screen luminance, EDID
    /// frame-average, else 300 nits.
    pub fn of(caps: &Capabilities) -> Self {
        let valid = |nits: &f64| nits.is_finite() && *nits > 0.;

        if let Some(row) = lookup(caps) {
            return Self {
                min: row.sdr_min,
                max: row.sdr_max,
                source: RangeSource::Table(row.label),
            };
        }

        let full = caps
            .displayid_luminance
            .as_ref()
            .and_then(|field| field.value.full_nits)
            .filter(valid);
        let average = caps
            .hdr
            .frame_average_nits
            .as_ref()
            .map(|field| field.value)
            .filter(valid);

        match (full, average) {
            (Some(nits), _) => Self::generic(nits, RangeSource::DisplayId),
            (None, Some(nits)) => Self::generic(nits, RangeSource::FrameAverage),
            (None, None) => Self::generic(DEFAULT_SDR_MAX_NITS, RangeSource::Default),
        }
    }

    /// `sdr_min + value / max x (sdr_max - sdr_min)`; a reading outside 0..=max is clamped.
    pub fn white(&self, value: u16, max: u16) -> f64 {
        let share = (f64::from(value) / f64::from(max.max(1))).clamp(0., 1.);

        self.min + share * (self.max - self.min)
    }

    /// `table Samsung Odyssey G9 C49G95T 60..350`, for reports.
    pub fn describe(&self) -> String {
        let source = match self.source {
            RangeSource::Table(label) => format!("table {label}"),
            RangeSource::DisplayId => "displayid full-screen".to_owned(),
            RangeSource::FrameAverage => "edid frame-average".to_owned(),
            RangeSource::Default => "default".to_owned(),
        };

        format!("{source} {:.0}..{:.0}", self.min, self.max)
    }
}

#[cfg(test)]
mod tests;
