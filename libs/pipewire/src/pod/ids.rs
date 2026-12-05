//! SPA ids used in POD objects for video negotiation and node control.
//!
//! Values from the PipeWire 1.6.11 tarball; each group names its header.
//! Basic POD types are [`super::Type`], choice kinds [`super::ChoiceKind`].
//! IO, meta and data types live in [`crate::abi`].

/// Object, command and event types (`spa/include/spa/utils/type.h`).
pub mod object_type {
    /// `SPA_TYPE_EVENT_Node`.
    pub const EVENT_NODE: u32 = 0x20002;
    /// `SPA_TYPE_COMMAND_Node`.
    pub const COMMAND_NODE: u32 = 0x30002;
    /// `SPA_TYPE_OBJECT_PropInfo`.
    pub const PROP_INFO: u32 = 0x40001;
    /// `SPA_TYPE_OBJECT_Props`.
    pub const PROPS: u32 = 0x40002;
    /// `SPA_TYPE_OBJECT_Format`.
    pub const FORMAT: u32 = 0x40003;
    /// `SPA_TYPE_OBJECT_ParamBuffers`.
    pub const PARAM_BUFFERS: u32 = 0x40004;
    /// `SPA_TYPE_OBJECT_ParamMeta`.
    pub const PARAM_META: u32 = 0x40005;
    /// `SPA_TYPE_OBJECT_ParamIO`.
    pub const PARAM_IO: u32 = 0x40006;
    /// `SPA_TYPE_OBJECT_ParamProfile`.
    pub const PARAM_PROFILE: u32 = 0x40007;
    /// `SPA_TYPE_OBJECT_ParamPortConfig`.
    pub const PARAM_PORT_CONFIG: u32 = 0x40008;
    /// `SPA_TYPE_OBJECT_ParamRoute`.
    pub const PARAM_ROUTE: u32 = 0x40009;
    /// `SPA_TYPE_OBJECT_Profiler`.
    pub const PROFILER: u32 = 0x4000a;
    /// `SPA_TYPE_OBJECT_ParamLatency`.
    pub const PARAM_LATENCY: u32 = 0x4000b;
    /// `SPA_TYPE_OBJECT_ParamProcessLatency`.
    pub const PARAM_PROCESS_LATENCY: u32 = 0x4000c;
    /// `SPA_TYPE_OBJECT_ParamTag`.
    pub const PARAM_TAG: u32 = 0x4000d;
}

/// Param ids, the object id of param objects
/// (`enum spa_param_type` in `spa/include/spa/param/param-types.h`).
pub mod param {
    pub const INVALID: u32 = 0;
    pub const PROP_INFO: u32 = 1;
    pub const PROPS: u32 = 2;
    pub const ENUM_FORMAT: u32 = 3;
    pub const FORMAT: u32 = 4;
    pub const BUFFERS: u32 = 5;
    pub const META: u32 = 6;
    pub const IO: u32 = 7;
    pub const LATENCY: u32 = 15;
    pub const PROCESS_LATENCY: u32 = 16;
    pub const TAG: u32 = 17;
}

/// Param info flags (`SPA_PARAM_INFO_*` in `spa/include/spa/param/param.h`).
pub mod param_info {
    pub const SERIAL: u32 = 1 << 0;
    pub const READ: u32 = 1 << 1;
    pub const WRITE: u32 = 1 << 2;
    pub const READWRITE: u32 = READ | WRITE;
}

/// Format object keys (`enum spa_format` in `spa/include/spa/param/format.h`).
pub mod format {
    /// Id, one of [`super::media_type`].
    pub const MEDIA_TYPE: u32 = 1;
    /// Id, one of [`super::media_subtype`].
    pub const MEDIA_SUBTYPE: u32 = 2;
    /// Id, one of [`super::video_format`].
    pub const VIDEO_FORMAT: u32 = 0x20001;
    /// Long DRM modifier; only with DMA-BUF.
    pub const VIDEO_MODIFIER: u32 = 0x20002;
    /// Rectangle.
    pub const VIDEO_SIZE: u32 = 0x20003;
    /// Fraction.
    pub const VIDEO_FRAMERATE: u32 = 0x20004;
    /// Fraction.
    pub const VIDEO_MAX_FRAMERATE: u32 = 0x20005;
    pub const VIDEO_COLOR_RANGE: u32 = 0x2000c;
    pub const VIDEO_COLOR_MATRIX: u32 = 0x2000d;
    pub const VIDEO_TRANSFER_FUNCTION: u32 = 0x2000e;
    pub const VIDEO_COLOR_PRIMARIES: u32 = 0x2000f;
}

/// Media types (`enum spa_media_type` in `spa/include/spa/param/format.h`).
pub mod media_type {
    pub const VIDEO: u32 = 2;
}

/// Media subtypes (`enum spa_media_subtype` in `spa/include/spa/param/format.h`).
pub mod media_subtype {
    pub const RAW: u32 = 1;
}

/// Raw video formats (`enum spa_video_format` in
/// `spa/include/spa/param/video/raw.h`).
pub mod video_format {
    pub const RGBX: u32 = 7;
    pub const BGRX: u32 = 8;
    pub const RGBA: u32 = 11;
    pub const BGRA: u32 = 12;
    /// 32-bit x:R:G:B 2:10:10:10 little endian.
    pub const XRGB_210LE: u32 = 80;
}

/// Buffers object keys (`SPA_PARAM_BUFFERS_*` in
/// `spa/include/spa/param/buffers.h`).
pub mod buffers {
    /// Int: number of buffers.
    pub const BUFFERS: u32 = 1;
    /// Int: data blocks (planes) per buffer.
    pub const BLOCKS: u32 = 2;
    /// Int: size of one data block.
    pub const SIZE: u32 = 3;
    /// Int: stride of one data block.
    pub const STRIDE: u32 = 4;
    /// Int: alignment of data block memory.
    pub const ALIGN: u32 = 5;
    /// Flags choice Int: mask of `1 << abi::data_type::*`.
    pub const DATA_TYPE: u32 = 6;
    /// Int: mask of required meta types.
    pub const META_TYPE: u32 = 7;
}

/// Meta object keys (`SPA_PARAM_META_*` in `spa/include/spa/param/buffers.h`).
pub mod meta {
    /// Id, one of `abi::meta`.
    pub const TYPE: u32 = 1;
    /// Int: maximum meta size.
    pub const SIZE: u32 = 2;
}

/// IO object keys (`SPA_PARAM_IO_*` in `spa/include/spa/param/buffers.h`).
pub mod io {
    /// Id, one of `abi::io_type`.
    pub const ID: u32 = 1;
    /// Int: size of the IO area.
    pub const SIZE: u32 = 2;
}

/// Node commands, the object id of `object_type::COMMAND_NODE` objects
/// (`enum spa_node_command` in `spa/include/spa/node/command.h`).
pub mod node_command {
    pub const SUSPEND: u32 = 0;
    pub const PAUSE: u32 = 1;
    pub const START: u32 = 2;
    pub const ENABLE: u32 = 3;
    pub const DISABLE: u32 = 4;
    pub const FLUSH: u32 = 5;
    pub const DRAIN: u32 = 6;
    pub const MARKER: u32 = 7;
    pub const PARAM_BEGIN: u32 = 8;
    pub const PARAM_END: u32 = 9;
    pub const REQUEST_PROCESS: u32 = 10;
    pub const USER: u32 = 11;
}

/// Node events, the object id of `object_type::EVENT_NODE` objects
/// (`enum spa_node_event` in `spa/include/spa/node/event.h`).
pub mod node_event {
    pub const ERROR: u32 = 0;
    pub const BUFFERING: u32 = 1;
    pub const REQUEST_REFRESH: u32 = 2;
    pub const REQUEST_PROCESS: u32 = 3;
    pub const USER: u32 = 4;
}

/// Object prop flags (`SPA_POD_PROP_FLAG_*` in `spa/include/spa/pod/pod.h`).
pub mod prop_flag {
    pub const READONLY: u32 = 1 << 0;
    pub const HARDWARE: u32 = 1 << 1;
    pub const HINT_DICT: u32 = 1 << 2;
    /// Both sides must have the prop when filtering.
    pub const MANDATORY: u32 = 1 << 3;
    /// Choices need no fixation.
    pub const DONT_FIXATE: u32 = 1 << 4;
    pub const DROP: u32 = 1 << 5;
}

/// Full-range RGB colorimetry for a BT.2020 PQ stream.
pub(crate) const PQ_COLORIMETRY: [(u32, u32); 4] = [
    (format::VIDEO_COLOR_RANGE, 1),
    (format::VIDEO_COLOR_MATRIX, 1),
    (format::VIDEO_TRANSFER_FUNCTION, 14),
    (format::VIDEO_COLOR_PRIMARIES, 7),
];
