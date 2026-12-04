use super::*;
#[derive(Clone, Copy, Debug)]
pub enum VrrPolicy {
    Off,
    Fullscreen,
    Always,
}

#[derive(Default, Debug)]
pub struct Overrides {
    pub peak_nits: Option<f64>,
    pub min_nits: Option<f64>,
    pub reference_white_nits: Option<f64>,
    pub vrr_policy: Option<VrrPolicy>,
}

impl Capabilities {
    pub fn peak_nits(&self) -> Option<Field<f64>> {
        self.hdr.peak_nits.clone().or_else(|| {
            self.displayid_luminance.as_ref().and_then(|v| {
                v.value
                    .peak_nits
                    .or(v.value.full_nits)
                    .map(|n| v.source.field(n))
            })
        })
    }

    pub fn min_nits(&self) -> Option<Field<f64>> {
        self.hdr.min_nits.clone().or_else(|| {
            self.displayid_luminance
                .as_ref()
                .and_then(|v| v.value.min_nits.map(|n| v.source.field(n)))
        })
    }

    pub fn apply(&mut self, values: &Overrides) -> Result<(), Error> {
        for n in [
            values.peak_nits,
            values.min_nits,
            values.reference_white_nits,
        ]
        .into_iter()
        .flatten()
        {
            if !n.is_finite() || n < 0. {
                return Err("invalid luminance override");
            }
        }
        if values.peak_nits == Some(0.) || values.reference_white_nits == Some(0.) {
            return Err("peak and reference white must be positive");
        }
        let peak = values
            .peak_nits
            .or_else(|| self.peak_nits().map(|n| n.value));
        let min = values.min_nits.or_else(|| self.min_nits().map(|n| n.value));
        if peak.zip(min).is_some_and(|(p, m)| p < m) {
            return Err("minimum exceeds peak");
        }
        let s = Source::Override;
        if let Some(v) = values.peak_nits {
            self.hdr.peak_nits = Some(s.field(v))
        }
        if let Some(v) = values.min_nits {
            self.hdr.min_nits = Some(s.field(v))
        }
        if let Some(v) = values.reference_white_nits {
            self.reference_white_nits = Some(s.field(v))
        }
        if let Some(v) = values.vrr_policy {
            self.vrr_policy = Some(s.field(v))
        }
        Ok(())
    }
}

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

/// Native-endian Linux DRM hdr_output_metadata with zeroed ABI padding.
pub fn hdr_output_metadata(c: &Capabilities, eotf: Eotf, m: &Mastering) -> Result<[u8; 32], Error> {
    if !c.hdr.supports(eotf as u8)
        || !c
            .hdr
            .static_descriptors
            .as_ref()
            .is_some_and(|v| v.value & 1 != 0)
    {
        return Err("unsupported static metadata or EOTF");
    }
    let p = m
        .primaries
        .or_else(|| c.primaries.as_ref().map(|v| v.value))
        .ok_or("missing mastering primaries")?;
    let mut blob = [0; 32];
    blob[4] = eotf as u8;
    let mut words = blob[6..30].as_chunks_mut::<2>().0.iter_mut();
    let mut put = |value: f64, scale: f64, limit: f64| -> Result<(), Error> {
        if !(0.0..=limit).contains(&value) {
            return Err("metadata field out of range");
        }
        let encoded = (value * scale).round() as u16;
        *words.next().ok_or("metadata payload overflow")? = encoded.to_ne_bytes();
        Ok(())
    };
    for [x, y] in p {
        put(x, 50000., 1.)?;
        put(y, 50000., 1.)?
    }
    let max = m.max_nits.or_else(|| c.peak_nits().map(|v| v.value));
    let min = m.min_nits.or_else(|| c.min_nits().map(|v| v.value));
    if max.zip(min).is_some_and(|(p, m)| p < m) {
        return Err("inverted mastering luminance range");
    }
    put(max.unwrap_or(0.), 1., 65535.)?;
    put(min.unwrap_or(0.), 10000., 6.5535)?;
    put(f64::from(m.max_cll), 1., 65535.)?;
    put(f64::from(m.max_fall), 1., 65535.)?;
    Ok(blob)
}
