//! Port params the node announces: EnumFormat, Format, Buffers, Meta and
//! IO objects (`spa/include/spa/param/format.h`, `video/raw.h`,
//! `buffers.h`, `param.h`), laid out like xdg-desktop-portal-wlr and
//! `pw_stream` producers.

use super::config::{Settings, VideoFormat};
use super::event::{MemoryKind, NegotiatedFormat};
use crate::Result;
use crate::abi::{io_buffers, io_type, meta};
use crate::pod::ids::{
    buffers, format, io, media_subtype, media_type, object_type, param, prop_flag,
};

use crate::pod::{self, Builder, Fraction, Id, Pod};

/// Buffers the node asks for: default, minimum, maximum.
pub(super) const BUFFERS_DEFAULT: i32 = 4;

pub(super) const BUFFERS_MIN: i32 = 2;

pub(super) const BUFFERS_MAX: i32 = 8;

/// Damage rectangles per VideoDamage meta.
pub(super) const DAMAGE_REGIONS: usize = 16;

/// Largest cursor bitmap in pixels per side (4 bytes per pixel).
pub(super) const CURSOR_MAX_SIDE: usize = 256;

/// Planes of every supported format: packed RGB, one plane for MemFd and
/// for the LINEAR modifier.
pub(super) const PLANES: u32 = 1;

const VARIABLE_FRAMERATE: Fraction = Fraction { num: 0, denom: 1 };

const MIN_FRAMERATE: Fraction = Fraction { num: 1, denom: 1 };

/// Negotiation progress the announced params depend on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FormatState {
    Unnegotiated,
    /// A Format with an open modifier arrived; the chosen modifier is
    /// announced first until the consumer fixes it.
    Fixating(NegotiatedFormat),
    Negotiated(NegotiatedFormat),
}

/// Writes every port param for `state` into `scratch` and returns the
/// pods, in announcement order. A `fixated` modifier choice comes first.
pub(super) fn port_params<'s>(
    settings: &Settings,
    fixated: Option<&NegotiatedFormat>,
    state: &FormatState,
    scratch: &'s mut Vec<u8>,
) -> Result<Vec<Pod<'s>>> {
    scratch.clear();
    let mut builder = Builder::new(scratch);

    if let Some(chosen) = fixated {
        write_fixated_enum_format(&mut builder, settings, chosen);
    }

    if !settings.modifiers.is_empty() {
        write_enum_format(&mut builder, settings, MemoryKind::DmaBuf);
    }

    write_enum_format(&mut builder, settings, MemoryKind::MemFd);

    if settings.formats.contains(&VideoFormat::Xrgb2101010Pq) {
        let frame = begin_video(&mut builder, param::ENUM_FORMAT);
        builder.prop(format::VIDEO_FORMAT, 0);
        builder.id(VideoFormat::Xrgb2101010Pq.spa_id());
        write_pq_colorimetry(&mut builder);
        write_ranges(&mut builder, settings);
        builder.pop(frame);
    }

    if let FormatState::Negotiated(negotiated) = state {
        write_format(&mut builder, negotiated);
        write_buffers(&mut builder, settings, negotiated.memory_kind());
        write_metas(&mut builder, settings);
    }

    write_io(&mut builder);
    builder.finish()?;

    split_pods(scratch)
}

/// Splits consecutive padded pods.
fn split_pods(mut bytes: &[u8]) -> Result<Vec<Pod<'_>>> {
    let mut pods = Vec::new();

    while !bytes.is_empty() {
        let (pod, rest) = Pod::parse_prefix(bytes)?;
        pods.push(pod);
        bytes = rest;
    }

    Ok(pods)
}

/// Opens an EnumFormat or Format object with video/raw media props.
fn begin_video(builder: &mut Builder<'_>, param_id: u32) -> pod::Frame {
    let frame = builder.push_object(object_type::FORMAT, param_id);
    builder.prop(format::MEDIA_TYPE, 0);
    builder.id(media_type::VIDEO);
    builder.prop(format::MEDIA_SUBTYPE, 0);
    builder.id(media_subtype::RAW);

    frame
}

/// Fixed stream size, framerate and maxFramerate range shared by all
/// EnumFormat pods.
fn write_ranges(builder: &mut Builder<'_>, settings: &Settings) {
    let max_rate = Fraction {
        num: settings.max_framerate,
        denom: 1,
    };

    builder.prop(format::VIDEO_SIZE, 0);
    builder.rectangle(settings.stream_size);
    builder.prop(format::VIDEO_FRAMERATE, 0);
    builder.fraction(VARIABLE_FRAMERATE);
    builder.prop(format::VIDEO_MAX_FRAMERATE, 0);
    builder.choice_range(max_rate, MIN_FRAMERATE, max_rate);
}

/// One EnumFormat pod for `kind`: every format, and for DmaBuf every
/// modifier as a mandatory, not-to-be-fixated choice.
fn write_enum_format(builder: &mut Builder<'_>, settings: &Settings, kind: MemoryKind) {
    let formats: Vec<Id> = settings
        .formats
        .iter()
        .filter(|format| **format != VideoFormat::Xrgb2101010Pq)
        .map(|format| Id(format.spa_id()))
        .collect();

    if formats.is_empty() {
        return;
    }

    let frame = begin_video(builder, param::ENUM_FORMAT);
    builder.prop(format::VIDEO_FORMAT, 0);
    write_id_choice(builder, &formats);

    if kind == MemoryKind::DmaBuf {
        let modifiers: Vec<i64> = settings
            .modifiers
            .iter()
            .map(|modifier| *modifier as i64)
            .collect();

        write_modifier_choice(builder, &modifiers);
    }

    write_ranges(builder, settings);
    builder.pop(frame);
}

/// EnumFormat pod with the chosen format and a single mandatory modifier
/// (second step of modifier fixation).
fn write_fixated_enum_format(
    builder: &mut Builder<'_>,
    settings: &Settings,
    chosen: &NegotiatedFormat,
) {
    let frame = begin_video(builder, param::ENUM_FORMAT);
    builder.prop(format::VIDEO_FORMAT, 0);
    builder.id(chosen.format.spa_id());

    let modifier = chosen.modifier.unwrap_or_default() as i64;
    builder.prop(format::VIDEO_MODIFIER, prop_flag::MANDATORY);
    builder.long(modifier);

    write_ranges(builder, settings);
    builder.pop(frame);
}

/// Plain Id for one value, else an Enum choice defaulting to the first.
fn write_id_choice(builder: &mut Builder<'_>, values: &[Id]) {
    match values {
        [single] => builder.id(single.0),
        [first, ..] => builder.choice_enum(*first, values),
        [] => {}
    }
}

/// Modifier prop: Enum choice of Longs, mandatory and not fixated by the
/// daemon so the consumer can pick.
fn write_modifier_choice(builder: &mut Builder<'_>, modifiers: &[i64]) {
    let Some(first) = modifiers.first() else {
        return;
    };

    builder.prop(
        format::VIDEO_MODIFIER,
        prop_flag::MANDATORY | prop_flag::DONT_FIXATE,
    );
    builder.choice_enum(*first, modifiers);
}

/// Format param echoing the negotiated format.
fn write_format(builder: &mut Builder<'_>, negotiated: &NegotiatedFormat) {
    let frame = begin_video(builder, param::FORMAT);
    builder.prop(format::VIDEO_FORMAT, 0);
    builder.id(negotiated.format.spa_id());

    if negotiated.format == VideoFormat::Xrgb2101010Pq {
        write_pq_colorimetry(builder);
    }

    if let Some(modifier) = negotiated.modifier {
        builder.prop(format::VIDEO_MODIFIER, prop_flag::MANDATORY);
        builder.long(modifier as i64);
    }

    builder.prop(format::VIDEO_SIZE, 0);
    builder.rectangle(negotiated.size);
    builder.prop(format::VIDEO_FRAMERATE, 0);
    builder.fraction(negotiated.framerate);
    builder.prop(format::VIDEO_MAX_FRAMERATE, 0);
    builder.fraction(negotiated.max_framerate);
    builder.pop(frame);
}

/// Buffers param for the negotiated memory kind, sized for the largest
/// stream so a resize needs no new buffers.
fn write_buffers(builder: &mut Builder<'_>, settings: &Settings, kind: MemoryKind) {
    let data_types = 1i32 << kind.data_type();
    let cursor = i32::from(settings.cursor_meta);

    let frame = builder.push_object(object_type::PARAM_BUFFERS, param::BUFFERS);
    builder.prop(buffers::BUFFERS, 0);
    builder.choice_range(BUFFERS_DEFAULT + cursor, BUFFERS_MIN + cursor, BUFFERS_MAX);
    builder.prop(buffers::BLOCKS, 0);
    builder.int(PLANES as i32);
    builder.prop(buffers::SIZE, 0);
    builder.int(settings.max_buffer_size() as i32);
    builder.prop(buffers::STRIDE, 0);
    builder.int(settings.max_stride() as i32);
    builder.prop(buffers::DATA_TYPE, 0);
    builder.choice_flags(data_types);
    builder.pop(frame);
}

/// Header, VideoCrop, VideoDamage and (when enabled) Cursor metas.
fn write_metas(builder: &mut Builder<'_>, settings: &Settings) {
    write_meta(builder, meta::HEADER, meta::HEADER_SIZE as i32);
    write_meta(builder, meta::VIDEO_CROP, meta::REGION_SIZE as i32);

    let damage_max = (meta::REGION_SIZE * DAMAGE_REGIONS) as i32;
    let damage_min = meta::REGION_SIZE as i32;
    write_meta_range(builder, meta::VIDEO_DAMAGE, damage_max, damage_min);

    if settings.cursor_meta {
        let max = cursor_meta_size(CURSOR_MAX_SIDE) as i32;
        // Every buffer must hold any legal sprite, including its original hotspot.
        write_meta(builder, meta::CURSOR, max);
    }
}

/// `spa_meta_cursor` + `spa_meta_bitmap` + a `side` x `side` ARGB image.
pub(super) fn cursor_meta_size(side: usize) -> usize {
    meta::CURSOR_SIZE + meta::BITMAP_SIZE + side * side * 4
}

fn write_meta(builder: &mut Builder<'_>, meta_type: u32, size: i32) {
    let frame = builder.push_object(object_type::PARAM_META, param::META);
    builder.prop(pod::ids::meta::TYPE, 0);
    builder.id(meta_type);
    builder.prop(pod::ids::meta::SIZE, 0);
    builder.int(size);
    builder.pop(frame);
}

/// Meta whose size may shrink to `min` (default and maximum `max`).
fn write_meta_range(builder: &mut Builder<'_>, meta_type: u32, max: i32, min: i32) {
    let frame = builder.push_object(object_type::PARAM_META, param::META);
    builder.prop(pod::ids::meta::TYPE, 0);
    builder.id(meta_type);
    builder.prop(pod::ids::meta::SIZE, 0);
    builder.choice_range(max, min, max);
    builder.pop(frame);
}

/// IO param: the port uses `spa_io_buffers`.
fn write_io(builder: &mut Builder<'_>) {
    let frame = builder.push_object(object_type::PARAM_IO, param::IO);
    builder.prop(io::ID, 0);
    builder.id(io_type::BUFFERS);
    builder.prop(io::SIZE, 0);
    builder.int(io_buffers::SIZE as i32);
    builder.pop(frame);
}

fn write_pq_colorimetry(builder: &mut Builder<'_>) {
    for (key, value) in crate::pod::ids::PQ_COLORIMETRY {
        builder.prop(key, 0);
        builder.id(value);
    }
}
