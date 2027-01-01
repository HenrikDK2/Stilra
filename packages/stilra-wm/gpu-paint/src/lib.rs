//! Renderer leaves over `State`: banner, colour tables, pinned uploads, primitives, HDR foregrounds and small scanout helpers,
//! the frame audit, capture readback, the SDR hardware switch and backdrop damage.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub mod audit;
pub mod backdrop_rules;
pub mod banner;
pub mod capture;
pub mod color;
pub mod display;
pub mod fake_cursor;
pub mod foreground;
pub mod hdr;
pub mod import;
pub mod output_icc;
pub mod pinned;
pub mod primitives;
pub mod propagation;
pub mod sdr_hardware;
pub mod targets;
pub mod trace;
