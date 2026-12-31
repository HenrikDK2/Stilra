//! Dashboard painting, calendar, live capture popover, and popup helpers.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod calendar;
pub mod context;
pub mod live;
pub mod paint;
pub mod popup;

pub use context::{AppIconPainter, PaintContext, clock_hour};
