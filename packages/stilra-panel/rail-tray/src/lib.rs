//! Panel rail widgets, layout, adaptive tray, app context menus, tooltips, dock pinning,
//! and rail click actions.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod app_menu;
pub mod app_tip;
pub mod pin;
pub mod pin_watch;
pub mod rail_actions;
pub mod tray;
pub mod widgets;

pub use panel_dashboard::RAIL_WIDTH;
pub use rail_actions::RailAction;
pub use widgets::{Colors, Kind, Plan, Rail, TILE_HEIGHT, TILE_PITCH, Widget, drag_started};
