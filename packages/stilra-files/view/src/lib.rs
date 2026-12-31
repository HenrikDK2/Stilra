//! File manager view domain: list, grid, thumbnails, viewport, filter, search,
//! theme settings, click timing, and status footer/scroll painting.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

pub mod click;
pub mod filter;
pub mod grid;
pub mod list;
pub mod paint;
pub mod search;
pub mod theme;
pub mod viewport;
