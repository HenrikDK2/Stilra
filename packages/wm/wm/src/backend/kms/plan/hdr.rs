use stilra_display::{Capabilities, Overrides};
use stilra_sys::drm::{self, Properties};

pub struct HdrPlan {
    pub peak: Option<f64>,
    pub min: Option<f64>,
    pub metadata: [u8; 32],
    colorspace: u64,
    bpc: u64,
    pub format: u32,
}

impl HdrPlan {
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

        // Content light levels are unknown until a renderer supplies them.
        let metadata = drm::pq_metadata(
            caps.peak_nits().map_or(0., |v| v.value),
            caps.min_nits().map_or(0., |v| v.value),
            0,
            0,
        )?;
        Ok(Self {
            peak: caps.peak_nits().map(|n| n.value),
            min: caps.min_nits().map(|n| n.value),
            metadata,
            colorspace,
            bpc: 10,
            format: drm::XR30,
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

pub struct ConnectorPlan {
    pub hdr: Option<HdrPlan>,
    pub sdr_format: u32,
    pub settings: Vec<Setting>,
    fallback: Option<String>,
}

impl ConnectorPlan {
    pub fn new(
        requested: bool,
        caps: Option<&mut Capabilities>,
        props: &Properties,
        formats: &[u32],
        overrides: &Overrides,
    ) -> Self {
        let (hdr, fallback) =
            match requested.then(|| HdrPlan::select(caps, props, formats, overrides)) {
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

    pub fn fallback_reason(&self) -> Option<&str> {
        self.fallback.as_deref()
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
