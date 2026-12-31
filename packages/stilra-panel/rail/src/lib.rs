//! Panel rail content, painting, window previews, and dock drag-and-drop state.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod content;
pub mod drop;
pub mod paint;
pub mod previews;

pub use content::{Content, PanelIcons};
pub use panel_dashboard::RAIL_WIDTH;
