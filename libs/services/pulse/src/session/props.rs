//! Volume properties of a stream as PipeWire sends them.

use stilra_pipewire::{
    Result,
    pod::{
        Builder, Id, Object, Pod,
        ids::{object_type, param},
    },
};

const MUTE: u32 = 0x10004;
const CHANNEL_VOLUMES: u32 = 0x10008;
const CHANNEL_MAP: u32 = 0x1000b;

/// A stored level is given to streams with fewer channels in this order, while a stream with
/// more finds the rest at zero. So the panel stores as many as 7.1 sound has.
pub(super) const CHANNELS: usize = 8;
/// Front left and right, rear left and right, front center, bass, side left and right.
const POSITIONS: [Id; CHANNELS] = [Id(3), Id(4), Id(12), Id(13), Id(5), Id(6), Id(7), Id(8)];
const MAX_CHANNELS: usize = 64;
const UNITY: f32 = 65_536.0;
/// Loudest linear level taken from the session, far above what any mixer sets.
const MAX_LINEAR: f32 = 1_000.0;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Level {
    /// Raw Pulse volume per channel.
    pub volume: Vec<u32>,
    pub muted: bool,
}

/// Pulse volumes are the cube root of PipeWire's linear ones.
fn raw(linear: f32) -> u32 {
    let linear = if linear.is_finite() { linear } else { 0.0 };

    (linear.clamp(0.0, MAX_LINEAR).cbrt() * UNITY).round() as u32
}

fn linear(raw: u32) -> f32 {
    (raw as f32 / UNITY).powi(3)
}

pub(super) fn write(level: &Level) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    let mut builder = Builder::new(&mut bytes);
    let volumes: Vec<f32> = level.volume.iter().copied().map(linear).collect();
    let object = builder.push_object(object_type::PROPS, param::PROPS);
    builder.prop(MUTE, 0);
    builder.bool(level.muted);
    builder.prop(CHANNEL_VOLUMES, 0);
    builder.array(&volumes);
    builder.prop(CHANNEL_MAP, 0);
    builder.array(&POSITIONS);
    builder.pop(object);
    builder.finish()?;

    Ok(bytes)
}

/// The level in `object`; `None` when it sets something else.
pub(super) fn read(object: &Object<'_>) -> Option<Level> {
    let volumes = object.find(CHANNEL_VOLUMES)?.value.as_array().ok()?;
    let volume: Vec<u32> = volumes
        .values()
        .into_iter()
        .take(MAX_CHANNELS)
        .map(|value| value.as_float().map(raw))
        .collect::<Result<_>>()
        .ok()?;
    let muted = object
        .find(MUTE)
        .and_then(|mute| mute.value.as_bool().ok())
        .unwrap_or(false);

    (!volume.is_empty()).then_some(Level { volume, muted })
}

/// The pod of [`write`], for a message.
pub(super) fn pod(bytes: &[u8]) -> Result<Pod<'_>> {
    Pod::parse(bytes)
}
