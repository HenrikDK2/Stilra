//! Window animation behaviour over `State`: dock peek and the tiling drop zone.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
pub mod indicator;
pub mod peek;
pub mod preview;
pub mod tile_preview;
pub mod workspace_swipe;
