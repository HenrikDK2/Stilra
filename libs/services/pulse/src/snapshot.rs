use super::wire::{Fields, SAMPLE_SPEC_LEN, TAG_SAMPLE_SPEC, TAG_USEC, USEC_LEN};
use std::io;

const VOLUME_UNITY: u64 = 65_536;

/// Rounding when converting between Pulse units and percent.
///
/// For example, `volume_percent(32768, VolumeRounding::Down)` returns 50.
#[derive(Clone, Copy)]
pub enum VolumeRounding {
    Down,
    Nearest,
    Up,
}

impl VolumeRounding {
    fn divide(self, numerator: u64, denominator: u64) -> u64 {
        match self {
            Self::Down => numerator / denominator,
            Self::Nearest => (numerator + denominator / 2) / denominator,
            Self::Up => numerator.div_ceil(denominator),
        }
    }
}

/// Convert a raw channel level to whole percent, including over-unity levels.
pub fn volume_percent(raw: u32, rounding: VolumeRounding) -> u32 {
    rounding.divide(u64::from(raw) * 100, VOLUME_UNITY) as u32
}

/// Convert whole percent to raw Pulse volume.
pub fn volume_raw(percent: u16, rounding: VolumeRounding) -> u32 {
    rounding.divide(u64::from(percent) * VOLUME_UNITY, 100) as u32
}

/// Latest Pulse state. Unavailable until all initial queries answer.
#[derive(Default, Debug)]
pub struct Audio {
    pub outputs: Vec<Endpoint>,
    pub inputs: Vec<Endpoint>,
    pub streams: Vec<Endpoint>,
    pub default_name: Option<String>,
    pub default_input_name: Option<String>,
    pub available: bool,
}

impl Audio {
    /// The output whose name matches the server's default sink name.
    pub fn default_sink(&self) -> Option<&Endpoint> {
        self.outputs
            .iter()
            .find(|e| Some(&e.name) == self.default_name.as_ref())
    }

    pub fn default_source(&self) -> Option<&Endpoint> {
        self.inputs
            .iter()
            .find(|input| Some(&input.name) == self.default_input_name.as_ref())
    }
}

/// One sink, source or playback stream.
#[derive(Debug)]
pub struct Endpoint {
    pub index: u32,
    pub name: String,
    pub label: String,
    pub muted: bool,
    /// Pulse software volume per channel, 65536 at unity.
    pub volume: Vec<u32>,
    /// Icon name of a stream: the application's icon name, else its binary name.
    pub icon: Option<String>,
}

/// Decodes sink or source list replies. Monitor sources follow their output.
pub(super) fn devices(fields: &mut Fields, inputs: bool) -> io::Result<Vec<Endpoint>> {
    let mut list = vec![];

    while !fields.0.is_empty() {
        let (endpoint, related) = device(fields)?;

        if !inputs || related == u32::MAX {
            list.push(endpoint);
        }
    }

    Ok(list)
}

/// Decodes a sink input list reply into endpoints.
pub(super) fn sink_inputs(fields: &mut Fields) -> io::Result<Vec<Endpoint>> {
    let mut list = vec![];

    while !fields.0.is_empty() {
        list.push(sink_input(fields)?);
    }

    Ok(list)
}

fn device(fields: &mut Fields) -> io::Result<(Endpoint, u32)> {
    let index = fields.num()?;
    let name = fields.text()?.unwrap_or_default().to_owned();
    let label = fields.text()?.unwrap_or(&name).to_owned();

    fields.fixed(TAG_SAMPLE_SPEC, SAMPLE_SPEC_LEN)?;
    fields.channels()?;
    // Owner module index.
    fields.num()?;
    let volume = fields.volume()?;
    let muted = fields.boolean()?;

    // Associated monitor source for a sink, or monitored sink for a source.
    let related = fields.num()?;
    fields.text()?;
    // Latency.
    fields.fixed(TAG_USEC, USEC_LEN)?;
    // Driver.
    fields.text()?;
    // Flags.
    fields.num()?;
    fields.app_properties()?;
    // Configured latency.
    fields.fixed(TAG_USEC, USEC_LEN)?;

    Ok((
        Endpoint {
            index,
            name,
            label,
            volume,
            muted,
            icon: None,
        },
        related,
    ))
}

fn sink_input(fields: &mut Fields) -> io::Result<Endpoint> {
    let index = fields.num()?;
    let name = fields.text()?.unwrap_or_default().to_owned();

    // Owner module, client and sink indices.
    fields.num()?;
    fields.num()?;
    fields.num()?;
    fields.fixed(TAG_SAMPLE_SPEC, SAMPLE_SPEC_LEN)?;
    fields.channels()?;
    let volume = fields.volume()?;

    // Buffer and sink latencies.
    fields.fixed(TAG_USEC, USEC_LEN)?;
    fields.fixed(TAG_USEC, USEC_LEN)?;
    // Resample method and driver.
    fields.text()?;
    fields.text()?;
    let muted = fields.boolean()?;
    let properties = fields.app_properties()?;
    let label = properties.name.unwrap_or_else(|| name.clone());
    let icon = properties.icon.or(properties.binary);

    Ok(Endpoint {
        index,
        name,
        label,
        volume,
        muted,
        icon,
    })
}
