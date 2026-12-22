use super::wire::{Fields, SAMPLE_SPEC_LEN, TAG_SAMPLE_SPEC, TAG_USEC, USEC_LEN};
use super::{
    apps::{AppClient, Identity},
    restore::Entry,
};
use std::io;

const VOLUME_UNITY: u64 = 65_536;

/// Convert whole percent to raw Pulse volume, rounded down. [`Endpoint::percent`] rounds to
/// the nearest percent, so every surface reads back the percent another one wrote.
///
/// ```
/// assert_eq!(stilra_pulse::volume_raw(50), 32_768);
/// ```
pub fn volume_raw(percent: u16) -> u32 {
    (u64::from(percent) * VOLUME_UNITY / 100) as u32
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
    /// A PipeWire session manager keeps the levels of silent apps, see [`crate::Session`].
    /// The entries then only cover notification sounds.
    pub session_managed: bool,
    /// Programs connected to the server. Empty unless [`crate::Client::watch_apps`] is on.
    pub clients: Vec<AppClient>,
    /// Levels the server keeps for the next stream. `None` until read, and unless apps are
    /// watched; empty when the server has no such list.
    pub entries: Option<Vec<Entry>>,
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
#[derive(Debug, Default)]
pub struct Endpoint {
    pub index: u32,
    pub name: String,
    pub label: String,
    pub muted: bool,
    /// Pulse software volume per channel, 65536 at unity.
    pub volume: Vec<u32>,
    /// Icon name of a stream: the application's icon name, else its binary name.
    pub icon: Option<String>,
    /// Who plays a stream; empty for devices.
    pub app: Identity,
    /// The server listed a new stream before it knew its level, which reads as zero until the
    /// next list.
    pub unsettled: bool,
}

impl Endpoint {
    /// Raw level of the loudest channel; zero without channels.
    pub fn level(&self) -> u32 {
        self.volume.iter().copied().max().unwrap_or(0)
    }

    /// Level of the loudest channel in the nearest whole percent, above 100 when amplified.
    pub fn percent(&self) -> u16 {
        volume_percent(self.level())
    }
}

/// Whole percent of a raw Pulse volume, to the nearest and above 100 when amplified.
///
/// ```
/// assert_eq!(stilra_pulse::volume_percent(32_768), 50);
/// ```
pub fn volume_percent(level: u32) -> u16 {
    let percent = (u64::from(level) * 100 + VOLUME_UNITY / 2) / VOLUME_UNITY;

    u16::try_from(percent).unwrap_or(u16::MAX)
}

/// `volume` with its loudest channel at `level` and the others in proportion.
///
/// ```
/// assert_eq!(stilra_pulse::scaled(&[100, 50], 40), [40, 20]);
/// ```
pub fn scaled(volume: &[u32], level: u32) -> Vec<u32> {
    let loudest = volume.iter().copied().max().unwrap_or(0);

    volume
        .iter()
        .map(|&channel| match loudest {
            0 => level,
            _ => (u64::from(channel) * u64::from(level) / u64::from(loudest)) as u32,
        })
        .collect()
}

/// A kept level for a stream with any number of channels: the known ones, then the loudest.
///
/// ```
/// let volume: Vec<u32> = stilra_pulse::spread(&[10, 40]).take(4).collect();
/// assert_eq!(volume, [10, 40, 40, 40]);
/// ```
pub fn spread(volume: &[u32]) -> impl Iterator<Item = u32> {
    let loudest = volume.iter().copied().max().unwrap_or(0);

    volume.iter().copied().chain(std::iter::repeat(loudest))
}

/// Marks streams that are new since `before` and still read zero. PipeWire lists a stream
/// first and its level a moment later.
pub(super) fn mark_unsettled(streams: &mut [Endpoint], before: &[Endpoint]) {
    for stream in streams {
        // perf-ok: a desktop plays some streams at once; a scan beats building an index
        stream.unsettled =
            stream.level() == 0 && !before.iter().any(|known| known.index == stream.index);
    }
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
            ..Endpoint::default()
        },
        related,
    ))
}

fn sink_input(fields: &mut Fields) -> io::Result<Endpoint> {
    let index = fields.num()?;
    let name = fields.text()?.unwrap_or_default().to_owned();

    // Owner module, client and sink indices.
    fields.num()?;
    let client = fields.num()?;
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
    let app = fields.app_properties()?.on_client(client);
    let label = app.name.clone().unwrap_or_else(|| name.clone());
    let icon = app.icon.clone().or_else(|| app.binary.clone());

    Ok(Endpoint {
        index,
        name,
        label,
        volume,
        muted,
        icon,
        app,
        unsettled: false,
    })
}

#[cfg(test)]
mod tests;
