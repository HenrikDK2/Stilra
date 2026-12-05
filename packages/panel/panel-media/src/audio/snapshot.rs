use super::wire::{Fields, SAMPLE_SPEC_LEN, TAG_SAMPLE_SPEC, TAG_USEC, USEC_LEN};
use std::io;

/// Latest Pulse state. Empty and unavailable until all three initial queries answer.
#[derive(Default, Debug)]
pub struct Audio {
    pub outputs: Vec<Endpoint>,
    pub streams: Vec<Endpoint>,
    pub default_name: Option<String>,
    pub available: bool,
}

impl Audio {
    /// The output whose name matches the server's default sink name.
    pub fn default_sink(&self) -> Option<&Endpoint> {
        self.outputs
            .iter()
            .find(|e| Some(&e.name) == self.default_name.as_ref())
    }
}

/// One sink (output) or sink input (stream).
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

/// Decodes a sink list reply into endpoints.
pub(super) fn sinks(fields: &mut Fields) -> io::Result<Vec<Endpoint>> {
    let mut list = vec![];

    while !fields.0.is_empty() {
        list.push(sink(fields)?);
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

fn sink(fields: &mut Fields) -> io::Result<Endpoint> {
    let index = fields.num()?;
    let name = fields.text()?.unwrap_or_default().to_owned();
    let label = fields.text()?.unwrap_or(&name).to_owned();

    fields.fixed(TAG_SAMPLE_SPEC, SAMPLE_SPEC_LEN)?;
    fields.channels()?;
    // Owner module index.
    fields.num()?;
    let volume = fields.volume()?;
    let muted = fields.boolean()?;

    // Monitor source index and name.
    fields.num()?;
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

    Ok(Endpoint {
        index,
        name,
        label,
        volume,
        muted,
        icon: None,
    })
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
