//! The HDR decision of one connector: EDID gate, connector properties, InfoFrame.
use stilra_display::{Capabilities, Overrides, WhiteSource};
use stilra_sys::drm::{self, Properties};

/// Peak and minimum the renderer assumes when the EDID reports none; the
/// InfoFrame carries the same values so the panel and the renderer agree.
pub const DEFAULT_PEAK_NITS: f64 = 1000.;
pub const DEFAULT_MIN_NITS: f64 = 0.005;

/// Bit of the EDID colorimetry block that announces `BT2020RGB`.
const BT2020_RGB_BIT: u16 = 1 << 7;

/// Static values of the configured `hdr-metadata`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Levels {
    /// EDID primaries; mastering maximum, MaxCLL and MaxFALL all the EDID maximum
    /// frame-average luminance (the effective SDR white without one), as KWin.
    Average,
    /// BT.2020; MaxCLL is the panel peak and MaxFALL the effective SDR white.
    Content,
    /// BT.2020; MaxCLL and MaxFALL zero.
    Unknown,
}

/// Runtime `hdr metadata` variant of the InfoFrame static values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MetadataMode {
    /// The plan's own: the configured `hdr-metadata` (`average` by default).
    #[default]
    Content,
    /// MaxCLL and MaxFALL zero ("unknown"), as `hdr-metadata = none`.
    None,
    /// MaxCLL, MaxFALL and the mastering maximum are the current SDR white.
    Capped,
}

impl MetadataMode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Content => "content",
            Self::None => "none",
            Self::Capped => "capped",
        }
    }
}

pub struct HdrPlan {
    pub peak: Option<f64>,
    pub min: Option<f64>,
    pub metadata: [u8; 32],
    /// EDID desired maximum frame-average luminance, for the SDR white.
    pub frame_average: Option<f64>,
    /// EDID panel chromaticity, for the native SDR gamut.
    pub primaries: Option<stilra_display::Primaries>,
    /// EDID fields the monitor is recognised by (per-monitor state).
    pub identity: stilra_display::EdidIdentity,
    /// Resolved SDR white and where it came from.
    pub white: u16,
    pub white_source: WhiteSource,
    /// SDR white range of the monitor (table, DisplayID, EDID, default), for the DDC model.
    pub range: stilra_display::Range,
    pub(super) colorspace: u64,
    pub(super) bpc: u64,
    pub format: u32,
    levels: Levels,
    /// Valid EDID primaries and white the `average` InfoFrame carries.
    chromaticity: Option<drm::Chromaticity>,
    /// Brightness percentage of the SDR white; MaxFALL is white × brightness.
    brightness: u8,
}

impl HdrPlan {
    /// Enum value of `BT2020_RGB` the plan requests.
    pub fn colorspace(&self) -> u64 {
        self.colorspace
    }

    /// Whether `other` commits the same InfoFrame and signalling.
    pub(super) fn same_as(&self, other: &Self) -> bool {
        (
            self.metadata,
            self.format,
            self.colorspace,
            self.bpc,
            self.white,
        ) == (
            other.metadata,
            other.format,
            other.colorspace,
            other.bpc,
            other.white,
        ) && self.peak == other.peak
            && self.min == other.min
    }

    /// MaxFALL for SDR white `white` nits: the rendered frame average is the
    /// white after the brightness percentage.
    fn max_fall(white: u16, brightness: u8) -> u16 {
        (u32::from(white) * u32::from(brightness) / 100).clamp(1, u32::from(u16::MAX)) as u16
    }

    /// The metadata blob of the configured levels at SDR white `white`. `average` with an
    /// EDID value is static: it does not follow the white or the brightness.
    pub fn metadata_with_white(&self, white: u16) -> Result<[u8; 32], String> {
        let peak = self.peak.unwrap_or(DEFAULT_PEAK_NITS);
        let min = self.min.unwrap_or(DEFAULT_MIN_NITS);
        let fall = Self::max_fall(white, self.brightness);

        Ok(match self.levels {
            Levels::Unknown => drm::pq_metadata(peak, min, 0, 0)?,
            Levels::Content => drm::pq_metadata(peak, min, peak.round() as u16, fall)?,
            Levels::Average => {
                let average = self
                    .frame_average
                    .filter(|nits| nits.is_finite() && *nits > 0.)
                    .map_or(fall, |nits| {
                        nits.round().clamp(1., f64::from(u16::MAX)) as u16
                    });

                // The mastering maximum may not sit below the minimum.
                drm::pq_metadata_with(
                    self.chromaticity,
                    f64::from(average).max(min),
                    min,
                    average,
                    average,
                )?
            }
        })
    }

    /// A remembered white beats the EDID estimate (never the config), so the renderer
    /// and the InfoFrame agree. The monitor's own brightness (DDC) is no source.
    pub fn known_white(&mut self, state: Option<f64>) {
        if !matches!(self.white_source, WhiteSource::Edid | WhiteSource::Default) {
            return;
        }

        if let Some(nits) = state.filter(|n| n.is_finite() && *n > 0.) {
            let white = nits.round().clamp(1., f64::from(u16::MAX)) as u16;

            if let Ok(metadata) = self.metadata_with_white(white) {
                self.white = white;
                self.white_source = WhiteSource::State;
                self.metadata = metadata;
            }
        }
    }

    /// The blob of runtime `mode` at SDR white `white` nits (times the brightness).
    pub fn metadata_variant(&self, mode: MetadataMode, white: u16) -> Result<[u8; 32], String> {
        let peak = self.peak.unwrap_or(DEFAULT_PEAK_NITS);
        let min = self.min.unwrap_or(DEFAULT_MIN_NITS);

        match mode {
            MetadataMode::Content => self.metadata_with_white(white),
            MetadataMode::None => Ok(drm::pq_metadata(peak, min, 0, 0)?),
            MetadataMode::Capped => {
                let cap = Self::max_fall(white, self.brightness);

                // The mastering maximum may not sit below the minimum.
                Ok(drm::pq_metadata(f64::from(cap).max(min), min, cap, cap)?)
            }
        }
    }

    /// `Ok` with the plan and, when `force` overrode the EDID, a warning per
    /// missing capability; without `force` the first missing one is the error.
    pub fn select(
        caps: Option<&mut Capabilities>,
        props: &Properties,
        formats: &[u32],
        overrides: &Overrides,
        brightness: u8,
        force: bool,
    ) -> Result<(Self, Vec<String>), String> {
        let caps = caps.ok_or("no HDR EDID block")?;
        let lacking = [
            (caps.hdr.eotfs.is_none(), "no HDR EDID block"),
            (
                !caps.hdr.supports(2)
                    || !caps
                        .hdr
                        .static_descriptors
                        .as_ref()
                        .is_some_and(|v| v.value & 1 != 0),
                "EDID lacks PQ static metadata type 1",
            ),
            (
                !caps
                    .colorimetry
                    .as_ref()
                    .is_some_and(|c| c.value.0 & BT2020_RGB_BIT != 0),
                "EDID lacks BT2020RGB colorimetry",
            ),
        ];
        let mut warnings = Vec::new();

        for (missing, reason) in lacking {
            match (missing, force) {
                (true, true) => warnings.push(format!("hdr = yes forces PQ: {reason}")),
                (true, false) => return Err(reason.into()),
                _ => {}
            }
        }

        caps.apply(overrides)?;

        for key in [drm::HDR_OUTPUT_METADATA, drm::COLORSPACE, drm::MAX_BPC] {
            if !props.contains_key(key) {
                return Err(format!("missing {key}"));
            }
        }

        let colorspace = props[drm::COLORSPACE]
            .enums
            .iter()
            .find(|(_, name)| name == "BT2020_RGB")
            .ok_or("missing BT2020_RGB")?
            .0;
        if !matches!(props[drm::MAX_BPC].values.as_slice(), [lo, hi] if *lo <= 10 && *hi >= 10) {
            return Err("max bpc lacks 10 bpc".into());
        }

        if !formats.contains(&drm::XR30) {
            return Err("no XR30 primary plane format".into());
        }

        let (white, white_source) = caps.reference_white();
        let white = white.round().clamp(1., f64::from(u16::MAX)) as u16;
        let peak = caps
            .peak_nits()
            .map(|v| v.value)
            .filter(|v| v.is_finite() && *v > 0.)
            .unwrap_or(DEFAULT_PEAK_NITS);
        let min = caps
            .min_nits()
            .map(|v| v.value)
            .filter(|min| *min < peak)
            .unwrap_or(if DEFAULT_MIN_NITS < peak {
                DEFAULT_MIN_NITS
            } else {
                0.
            });
        let levels = match overrides {
            Overrides {
                unknown_light_levels: true,
                ..
            } => Levels::Unknown,
            Overrides {
                content_light_levels: true,
                ..
            } => Levels::Content,
            _ => Levels::Average,
        };

        let mut plan = Self {
            frame_average: caps.hdr.frame_average_nits.as_ref().map(|n| n.value),
            primaries: caps.primaries.as_ref().map(|p| p.value),
            identity: stilra_display::EdidIdentity::of(caps),
            white,
            white_source,
            range: stilra_display::Range::of(caps),
            peak: Some(peak),
            min: Some(min),
            metadata: [0; 32],
            colorspace,
            bpc: 10,
            format: drm::XR30,
            levels,
            chromaticity: caps
                .primaries
                .as_ref()
                .and_then(|p| stilra_display::native_gamut(&p.value).ok()),
            brightness,
        };

        plan.metadata = plan.metadata_with_white(white)?;

        Ok((plan, warnings))
    }
}
