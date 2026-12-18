//! Shared-memory ABI pinned to PipeWire 1.6.11.
//!
//! Source: nixpkgs `pipewire.src`, tag `refs/tags/1.6.11`, tag commit
//! `4287f31510771fc999f8a58a024c81ca10b8d55f`
//! (`https://gitlab.freedesktop.org/pipewire/pipewire`, tarball hash
//! `sha256-QNEU3nPvn//TOoN984TlH6zT59HYTS4UDyzZW9/SgCQ=`). Offsets were
//! taken with `offsetof`/`sizeof` on x86_64 (LP64) against:
//! - `src/pipewire/private.h`: `struct pw_node_activation`,
//!   `struct pw_node_activation_state`, `PW_VERSION_NODE_ACTIVATION`
//! - `spa/include/spa/node/io.h`: `spa_io_buffers`, `spa_io_clock`,
//!   `spa_io_position`, `enum spa_io_type`, `SPA_STATUS_*`
//! - `spa/include/spa/buffer/meta.h`, `buffer.h`: meta structs, data types
//!
//! `pw_node_activation` is private (not in installed headers). Re-check
//! every value here after each nixpkgs PipeWire bump: the versions must
//! match `nix/upstream-pins.toml` (`stilra-dev check-pins`), see
//! `docs/development/upstream-pins.md`.

/// PipeWire release this ABI was pinned to and tested against.
pub const PIPEWIRE_VERSION: &str = "1.6.11";

/// Oldest daemon accepted: older releases may use a different shm ABI.
/// Newer daemons (nixpkgs ships 1.6.12 and later) are tried; the exact
/// node activation version check fails closed on a changed layout.
pub const MIN_PIPEWIRE_VERSION: &str = "1.6.11";

/// [`Error::VersionMismatch`](crate::Error::VersionMismatch) `what` of the
/// Core Info gate: `expected` and `found` are [`parse_version`] values.
pub const CORE_VERSION: &str = "PipeWire core version (major * 10000 + minor * 100 + patch)";

/// `major * 10000 + minor * 100 + patch` of a PipeWire version string.
/// Tolerates a leading `v`, a suffix such as `-rc1` or `+git`, a missing
/// patch and extra components (`1.7.0.1`). `None` when no numeric
/// `major.minor` prefix exists.
pub fn parse_version(version: &str) -> Option<u32> {
    let mut parts = version.trim().trim_start_matches('v').split('.');
    let mut number = |required: bool| -> Option<Option<u32>> {
        let Some(part) = parts.next() else {
            return required.then_some(None);
        };
        let digits = part.bytes().take_while(u8::is_ascii_digit).count();

        if digits == 0 {
            return required.then_some(None);
        }

        Some(part[..digits].parse::<u32>().ok())
    };
    let major = number(true)??;
    let minor = number(true)??;
    let patch = number(false).flatten().unwrap_or(0);

    major
        .checked_mul(10_000)?
        .checked_add(minor.min(99) * 100 + patch.min(99))
}

/// `major.minor.patch` of a [`parse_version`] value.
pub fn format_version(encoded: u32) -> String {
    let (major, rest) = (encoded / 10_000, encoded % 10_000);

    format!("{major}.{}.{}", rest / 100, rest % 100)
}

/// Whether a daemon reporting `version` can be served: at or above
/// [`MIN_PIPEWIRE_VERSION`], or unparsable (tried anyway).
pub fn version_supported(version: &str) -> bool {
    match (parse_version(version), parse_version(MIN_PIPEWIRE_VERSION)) {
        (Some(found), Some(min)) => found >= min,
        _ => true,
    }
}

#[cfg(test)]
mod version_tests {
    use super::*;

    #[test]
    fn parses_release_and_edge_forms() {
        assert_eq!(parse_version("1.6.11"), Some(10611));
        assert_eq!(parse_version("1.6.12"), Some(10612));
        assert!(parse_version("1.6.12") > parse_version(PIPEWIRE_VERSION));
        assert_eq!(parse_version("1.7.0-rc1"), Some(10700));
        assert_eq!(parse_version("1.7.0.1"), Some(10700));
        assert_eq!(parse_version("v2.0.0"), Some(20000));
        assert_eq!(parse_version("1.8"), Some(10800));
        assert_eq!(parse_version("1.8+git"), Some(10800));
        assert_eq!(parse_version("2.1.3"), Some(20103));
        assert_eq!(parse_version(""), None);
        assert_eq!(parse_version("abc"), None);
        assert_eq!(parse_version("1"), None);
        assert_eq!(parse_version("99999999999.0.0"), None);
    }

    #[test]
    fn formats_what_it_parses() {
        for version in ["1.6.11", "1.6.12", "1.7.0", "2.0.3", "0.3.80"] {
            assert_eq!(
                parse_version(version).map(format_version).as_deref(),
                Some(version)
            );
        }
    }

    #[test]
    fn accepts_at_or_above_minimum_and_unknown() {
        for ok in ["1.6.11", "1.6.12", "1.6.99", "1.7.0-rc1", "2.0.0", "weird"] {
            assert!(version_supported(ok), "{ok}");
        }

        for bad in ["0.3.80", "1.0.0", "1.6.10"] {
            assert!(!version_supported(bad), "{bad}");
        }
    }
}

/// `PW_VERSION_NODE_ACTIVATION` (`src/pipewire/private.h` at the pinned
/// commit): written to and expected in
/// `client_version` / `server_version`.
pub const NODE_ACTIVATION_VERSION: u32 = 1;

/// Byte layout of `struct pw_node_activation`.
pub mod activation {
    /// `sizeof(struct pw_node_activation)`.
    pub const SIZE: usize = 2312;

    /// `uint32_t status`: one of the `STATUS_*` values below.
    pub const STATUS: usize = 0;

    /// Bitfield word after `status`: `version:1`, `pending_sync:1`,
    /// `pending_new_pos:1` (GCC x86_64 allocates bitfields LSB first).
    pub const BITS: usize = 4;
    pub const BIT_VERSION: u32 = 1 << 0;
    pub const BIT_PENDING_SYNC: u32 = 1 << 1;
    pub const BIT_PENDING_NEW_POS: u32 = 1 << 2;

    /// `struct pw_node_activation_state state[2]`; `state[0]` is current.
    pub const STATE: usize = 8;

    /// `sizeof(struct pw_node_activation_state)`.
    pub const STATE_SIZE: usize = 12;

    /// `state[0].status` (int).
    pub const STATE0_STATUS: usize = STATE;

    /// `state[0].required` (int32): signals needed before the node runs.
    pub const STATE0_REQUIRED: usize = STATE + 4;

    /// `state[0].pending` (int32): signals still outstanding this cycle.
    pub const STATE0_PENDING: usize = STATE + 8;

    pub const SIGNAL_TIME: usize = 32;
    pub const AWAKE_TIME: usize = 40;
    pub const FINISH_TIME: usize = 48;
    pub const PREV_SIGNAL_TIME: usize = 56;
    pub const REPOSITION: usize = 64;
    pub const SEGMENT: usize = 248;
    pub const SEGMENT_OWNER: usize = 432;
    pub const PREV_AWAKE_TIME: usize = 496;
    pub const PREV_FINISH_TIME: usize = 504;
    pub const PADDING: usize = 512;
    pub const CLIENT_VERSION: usize = 540;
    pub const SERVER_VERSION: usize = 544;
    pub const ACTIVE_DRIVER_ID: usize = 548;
    pub const DRIVER_ID: usize = 552;
    pub const FLAGS: usize = 556;

    /// Embedded `struct spa_io_position`; see [`super::position`].
    pub const POSITION: usize = 560;

    pub const SYNC_TIMEOUT: usize = 2248;
    pub const SYNC_LEFT: usize = 2256;

    /// `float cpu_load[3]`: short, medium, long average.
    pub const CPU_LOAD: usize = 2264;

    pub const XRUN_COUNT: usize = 2276;
    pub const XRUN_TIME: usize = 2280;
    pub const XRUN_DELAY: usize = 2288;
    pub const MAX_DELAY: usize = 2296;
    pub const COMMAND: usize = 2304;
    pub const REPOSITION_OWNER: usize = 2308;

    pub const STATUS_NOT_TRIGGERED: u32 = 0;
    pub const STATUS_TRIGGERED: u32 = 1;
    pub const STATUS_AWAKE: u32 = 2;
    pub const STATUS_FINISHED: u32 = 3;
    pub const STATUS_INACTIVE: u32 = 4;

    pub const COMMAND_NONE: u32 = 0;
    pub const COMMAND_START: u32 = 1;
    pub const COMMAND_STOP: u32 = 2;

    /// `PW_NODE_ACTIVATION_FLAG_*` for `flags`.
    pub const FLAG_PROFILER: u32 = 1 << 0;
    pub const FLAG_ASYNC: u32 = 1 << 1;

    /// `DEFAULT_SYNC_TIMEOUT` (`src/pipewire/impl-node.c`): 5 s in ns.
    pub const DEFAULT_SYNC_TIMEOUT: u64 = 5_000_000_000;
}

/// Byte layout of `struct spa_io_position` (relative to its start).
pub mod position {
    /// `sizeof(struct spa_io_position)`.
    pub const SIZE: usize = 1688;

    /// Embedded `struct spa_io_clock`; see [`super::clock`].
    pub const CLOCK: usize = 0;

    /// Embedded `struct spa_io_video_size` (40 bytes).
    pub const VIDEO: usize = 160;

    /// `int64_t offset`.
    pub const OFFSET: usize = 200;

    /// `uint32_t state`: one of the `STATE_*` values below.
    pub const STATE: usize = 208;

    pub const N_SEGMENTS: usize = 212;
    pub const SEGMENTS: usize = 216;

    /// `sizeof(struct spa_io_segment)`.
    pub const SEGMENT_SIZE: usize = 184;

    pub const STATE_STOPPED: u32 = 0;
    pub const STATE_STARTING: u32 = 1;
    pub const STATE_RUNNING: u32 = 2;
}

/// Byte layout of `struct spa_io_clock` (relative to its start).
pub mod clock {
    /// `sizeof(struct spa_io_clock)`.
    pub const SIZE: usize = 160;

    pub const FLAGS: usize = 0;
    pub const ID: usize = 4;

    /// `char name[64]`.
    pub const NAME: usize = 8;
    pub const NAME_SIZE: usize = 64;

    pub const NSEC: usize = 72;

    /// `struct spa_fraction rate` (num u32, denom u32).
    pub const RATE: usize = 80;

    pub const POSITION: usize = 88;
    pub const DURATION: usize = 96;
    pub const DELAY: usize = 104;

    /// `double rate_diff`.
    pub const RATE_DIFF: usize = 112;

    pub const NEXT_NSEC: usize = 120;

    /// `struct spa_fraction target_rate`.
    pub const TARGET_RATE: usize = 128;

    pub const TARGET_DURATION: usize = 136;
    pub const TARGET_SEQ: usize = 144;
    pub const CYCLE: usize = 148;
    pub const XRUN: usize = 152;

    /// `SPA_IO_CLOCK_FLAG_*` (`spa/include/spa/node/io.h`).
    pub const FLAG_FREEWHEEL: u32 = 1 << 0;
    pub const FLAG_XRUN_RECOVER: u32 = 1 << 1;
}

/// Byte layout of `struct spa_io_buffers`.
pub mod io_buffers {
    pub const SIZE: usize = 8;

    /// `int32_t status`: `SPA_STATUS_*` bits.
    pub const STATUS: usize = 0;

    /// `uint32_t buffer_id`.
    pub const BUFFER_ID: usize = 4;
}

/// `SPA_STATUS_*` values for `spa_io_buffers.status`.
pub mod status {
    pub const OK: u32 = 0;
    pub const NEED_DATA: u32 = 1 << 0;
    pub const HAVE_DATA: u32 = 1 << 1;
    pub const STOPPED: u32 = 1 << 2;
    pub const DRAINED: u32 = 1 << 3;
}

/// `enum spa_io_type`.
pub mod io_type {
    pub const INVALID: u32 = 0;
    pub const BUFFERS: u32 = 1;
    pub const RANGE: u32 = 2;
    pub const CLOCK: u32 = 3;
    pub const LATENCY: u32 = 4;
    pub const CONTROL: u32 = 5;
    pub const NOTIFY: u32 = 6;
    pub const POSITION: u32 = 7;
    pub const RATE_MATCH: u32 = 8;
    pub const MEMORY: u32 = 9;
    pub const ASYNC_BUFFERS: u32 = 10;
}

/// `enum spa_meta_type` and meta struct sizes.
pub mod meta {
    pub const HEADER: u32 = 1;
    pub const VIDEO_CROP: u32 = 2;
    pub const VIDEO_DAMAGE: u32 = 3;
    pub const BITMAP: u32 = 4;
    pub const CURSOR: u32 = 5;

    /// `sizeof(struct spa_meta_header)`: flags u32, offset u32, pts i64,
    /// dts_offset i64, seq u64.
    pub const HEADER_SIZE: usize = 32;
    pub const HEADER_FLAGS: usize = 0;
    pub const HEADER_OFFSET: usize = 4;
    pub const HEADER_PTS: usize = 8;
    pub const HEADER_DTS_OFFSET: usize = 16;
    pub const HEADER_SEQ: usize = 24;

    /// `SPA_META_HEADER_FLAG_*`.
    pub const HEADER_FLAG_DISCONT: u32 = 1 << 0;
    pub const HEADER_FLAG_CORRUPTED: u32 = 1 << 1;

    /// `sizeof(struct spa_meta_region)`: x i32, y i32, w u32, h u32.
    pub const REGION_SIZE: usize = 16;
    pub const REGION_X: usize = 0;
    pub const REGION_Y: usize = 4;
    pub const REGION_WIDTH: usize = 8;
    pub const REGION_HEIGHT: usize = 12;

    /// `sizeof(struct spa_meta_cursor)`: id, flags, position (x, y),
    /// hotspot (x, y), bitmap_offset.
    pub const CURSOR_SIZE: usize = 28;
    pub const CURSOR_ID: usize = 0;
    pub const CURSOR_FLAGS: usize = 4;
    pub const CURSOR_POSITION: usize = 8;
    pub const CURSOR_HOTSPOT: usize = 16;
    pub const CURSOR_BITMAP_OFFSET: usize = 24;

    /// `sizeof(struct spa_meta_bitmap)`: format, size (w, h), stride,
    /// offset.
    pub const BITMAP_SIZE: usize = 20;
    pub const BITMAP_FORMAT: usize = 0;
    pub const BITMAP_SIZE_FIELD: usize = 4;
    pub const BITMAP_STRIDE: usize = 12;
    pub const BITMAP_OFFSET: usize = 16;
}

/// `enum spa_data_type`.
pub mod data_type {
    pub const INVALID: u32 = 0;
    pub const MEM_PTR: u32 = 1;
    pub const MEM_FD: u32 = 2;
    pub const DMA_BUF: u32 = 3;
    pub const MEM_ID: u32 = 4;
}

/// `SPA_DATA_FLAG_*` for `spa_data.flags`
/// (`spa/include/spa/buffer/buffer.h`).
pub mod data_flag {
    pub const READABLE: u32 = 1 << 0;
    pub const WRITABLE: u32 = 1 << 1;
    pub const DYNAMIC: u32 = 1 << 2;
    pub const READWRITE: u32 = READABLE | WRITABLE;
    pub const MAPPABLE: u32 = 1 << 3;
}

/// `struct spa_chunk` layout and `SPA_CHUNK_FLAG_*`.
pub mod chunk {
    pub const SIZE: usize = 16;
    pub const OFFSET: usize = 0;
    pub const BYTES: usize = 4;
    pub const STRIDE: usize = 8;
    pub const FLAGS: usize = 12;
    pub const FLAG_CORRUPTED: u32 = 1 << 0;
}
