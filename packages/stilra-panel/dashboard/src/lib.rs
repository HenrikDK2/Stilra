//! Dashboard drawer state, layout, detail models, controls, and typed panel errors.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod control;
pub mod details;
pub mod drawer;
pub mod error;
pub mod property;
pub mod style;

pub use control::{
    Control, Detail, battery_glyph, battery_low, battery_power_name, battery_status,
};
pub use error::{PanelError, Result};
pub use style::{Color, DockMotion, Indicator, RAIL_WIDTH, ResourceUsage, ServiceView, TextStyle};
