use stilra_display::{Capabilities, Overrides, WhiteSource};
use stilra_sys::drm::{self, Properties};

pub struct HdrPlan {
    pub peak: Option<f64>,
    pub min: Option<f64>,
    pub metadata: [u8; 32],
    /// EDID desired maximum frame-average luminance, for the SDR white.
    pub frame_average: Option<f64>,
    /// EDID panel chromaticity, for the native SDR gamut.
    pub primaries: Option<stilra_display::Primaries>,
    /// Resolved SDR white and where it came from.
    pub white: u16,
    pub white_source: WhiteSource,
    colorspace: u64,
    bpc: u64,
    pub format: u32,
    /// `hdr-metadata = none`: MaxCLL and MaxFALL stay 0.
    unknown_light_levels: bool,
}

impl HdrPlan {
    /// Enum value of `BT2020_RGB` the plan requests.
    pub fn colorspace(&self) -> u64 {
        self.colorspace
    }

    /// The metadata blob with MaxFALL set to `white`; all zero levels stay zero.
    pub fn metadata_with_white(&self, white: u16) -> Result<[u8; 32], String> {
        let peak = self.peak.unwrap_or(0.);

        let (cll, fall) = if self.unknown_light_levels {
            (0, 0)
        } else {
            (peak.round() as u16, white)
        };

        Ok(drm::pq_metadata(peak, self.min.unwrap_or(0.), cll, fall)?)
    }

    pub fn select(
        caps: Option<&mut Capabilities>,
        props: &Properties,
        formats: &[u32],
        overrides: &Overrides,
    ) -> Result<Self, String> {
        let caps = caps.ok_or("no HDR EDID block")?;

        if caps.hdr.eotfs.is_none() {
            return Err("no HDR EDID block".into());
        }

        if !caps.hdr.supports(2)
            || !caps
                .hdr
                .static_descriptors
                .as_ref()
                .is_some_and(|v| v.value & 1 != 0)
        {
            return Err("EDID lacks PQ static metadata type 1".into());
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

        // MaxCLL is the output peak and MaxFALL the SDR white, so the monitor
        // has no reason to re-tone-map the frame.
        let (white, white_source) = caps.reference_white();
        let white = white.round().clamp(1., f64::from(u16::MAX)) as u16;
        let peak = caps.peak_nits().map_or(0., |v| v.value);

        let (max_cll, max_fall) = if overrides.unknown_light_levels {
            (0, 0)
        } else {
            (peak.round() as u16, white)
        };
        let metadata = drm::pq_metadata(
            peak,
            caps.min_nits().map_or(0., |v| v.value),
            max_cll,
            max_fall,
        )?;
        Ok(Self {
            frame_average: caps.hdr.frame_average_nits.as_ref().map(|n| n.value),
            primaries: caps.primaries.as_ref().map(|p| p.value),
            white,
            white_source,
            peak: caps.peak_nits().map(|n| n.value),
            min: caps.min_nits().map(|n| n.value),
            metadata,
            colorspace,
            bpc: 10,
            format: drm::XR30,
            unknown_light_levels: overrides.unknown_light_levels,
        })
    }
}

/// Values used by the initial atomic request and by its restore request.
pub struct Setting {
    pub key: &'static str,
    pub id: u32,
    pub value: u64,
    pub previous: u64,
    pub sdr: u64,
}

/// Whether a connector should enter HDR signalling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// `hdr = no` or `--hdr off`.
    Off,
    /// No setting: HDR when the display reports PQ, else SDR without complaint.
    Auto,
    /// `hdr = yes` or `--hdr on`: a refusal is a warning.
    On,
}

impl From<bool> for Request {
    fn from(on: bool) -> Self {
        if on { Self::On } else { Self::Off }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub struct ConnectorPlan {
    request: Request,
    pub hdr: Option<HdrPlan>,
    pub sdr_format: u32,
    pub settings: Vec<Setting>,
    fallback: Option<String>,
}

impl ConnectorPlan {
    pub fn new(
        request: Request,
        caps: Option<&mut Capabilities>,
        props: &Properties,
        formats: &[u32],
        overrides: &Overrides,
    ) -> Self {
        let (hdr, fallback) = match (request != Request::Off)
            .then(|| HdrPlan::select(caps, props, formats, overrides))
        {
            Some(Ok(plan)) => (Some(plan), None),
            Some(Err(reason)) => (None, Some(reason)),
            None => (None, None),
        };
        let sdr_bpc = props
            .get(drm::MAX_BPC)
            .map_or(8, |p| match p.values.as_slice() {
                [lo, hi] if lo <= hi => 8u64.clamp(*lo, *hi),
                _ => p.value,
            });
        let settings = [
            (drm::HDR_OUTPUT_METADATA, 0),
            (drm::COLORSPACE, hdr.as_ref().map_or(0, |h| h.colorspace)),
            (drm::MAX_BPC, hdr.as_ref().map_or(sdr_bpc, |h| h.bpc)),
        ]
        .into_iter()
        .filter_map(|(key, value)| {
            props.get(key).map(|p| Setting {
                key,
                id: p.id,
                value,
                previous: p.value,
                sdr: if key == drm::MAX_BPC { sdr_bpc } else { 0 },
            })
        })
        .collect();
        Self {
            request,
            sdr_format: if hdr.is_some() && !formats.contains(&super::FORMAT) {
                drm::XR30
            } else {
                super::FORMAT
            },
            hdr,
            settings,
            fallback,
        }
    }

    /// Why the connector stayed SDR despite being asked for HDR.
    pub fn fallback_reason(&self) -> Option<&str> {
        self.fallback.as_deref()
    }

    /// Logs the connector's HDR decision and the exact property values the
    /// first atomic commit carries, so a log shows why a display stayed SDR.
    pub fn log(&self, output: &str) {
        let message = self.describe();

        if self.hdr.is_none() && self.request == Request::On && self.fallback.is_some() {
            stilra_log::warn!("kms", output = output, "{message}");
        } else {
            stilra_log::info!("kms", output = output, "{message}");
        }
    }

    /// Property changes of the first atomic commit, or of the SDR retry.
    pub fn values(&self, retry: bool) -> String {
        self.settings
            .iter()
            .map(|p| match &self.hdr {
                Some(h) if p.key == drm::HDR_OUTPUT_METADATA && !retry => {
                    format!("{}=blob({})", p.key, hex(&h.metadata))
                }
                _ if retry => format!("{}: {} -> {}", p.key, p.value, p.sdr),
                _ => format!("{}: {} -> {}", p.key, p.previous, p.value),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The HDR decision with the committed values or the reason for SDR.
    pub fn describe(&self) -> String {
        match (&self.hdr, &self.fallback, self.request) {
            (Some(h), ..) => format!(
                "HDR on: format={} peak_nits={:?} min_nits={:?} reference_white={} ({}) {}",
                String::from_utf8_lossy(&h.format.to_le_bytes()),
                h.peak,
                h.min,
                h.white,
                h.white_source.as_str(),
                self.values(false)
            ),
            (None, Some(reason), Request::On) => {
                format!("HDR requested but SDR fallback: {reason}")
            }
            (None, Some(reason), _) => format!("HDR not used (auto): {reason}"),
            (None, None, _) => format!("HDR off: {}", self.values(false)),
        }
    }

    pub fn print(&self) {
        let format = self.hdr.as_ref().map_or(super::FORMAT, |h| h.format);
        println!("format={}", String::from_utf8_lossy(&format.to_le_bytes()));

        if let Some(reason) = &self.fallback {
            println!("SDR fallback: {reason}");
        }

        for p in &self.settings {
            if p.key == drm::HDR_OUTPUT_METADATA
                && let Some(h) = &self.hdr
            {
                print!("{} id={} blob=", p.key, p.id);

                for byte in h.metadata {
                    print!("{byte:02x}");
                }

                println!();
            } else {
                println!("{} id={} value={}", p.key, p.id, p.value);
            }
        }
    }

    pub fn print_restore(&self) {
        if self.hdr.is_some() {
            println!(
                "on HDR rejection: format={}",
                String::from_utf8_lossy(&self.sdr_format.to_le_bytes())
            );

            for p in &self.settings {
                println!("retry: {} id={} value={}", p.key, p.id, p.sdr);
            }
        }

        for p in &self.settings {
            println!("restore: {} id={} value={}", p.key, p.id, p.previous);
        }
    }
}
