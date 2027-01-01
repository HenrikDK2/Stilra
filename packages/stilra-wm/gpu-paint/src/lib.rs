//! Renderer leaves over `State`: banner, colour tables, pinned uploads, primitives, per-monitor images, HDR foregrounds and small scanout helpers.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub mod backdrop_rules;
pub mod banner;
pub mod color;
pub mod foreground;
pub mod import;
pub mod output_icc;
pub mod pinned;
pub mod primitives;
pub mod shown;
pub mod trace;
pub mod view;
