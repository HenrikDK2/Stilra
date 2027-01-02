//! Traits of `State` that the crates above call, and the seat, popup and foreign-link upkeep behind them.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod contracts;
pub mod cursor_shape;
pub mod foreign_links;
pub mod input_lock;
pub mod input_popups;
pub mod panel_batch;
pub mod panel_capture;
pub mod panel_capture_hold;
pub mod panel_hold;
pub mod shortcuts;
pub mod workspace_swipe;
pub mod xwayland_keys;
