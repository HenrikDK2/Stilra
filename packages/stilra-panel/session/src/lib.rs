//! Panel session state: configuration, desktop workspace/window tracking, status providers,
//! and D-Bus/Pulse/tray service adapters.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod apps;
pub mod clock;
pub mod config;
pub mod desktop;
pub mod providers;
pub mod services;

pub use config::{Config, DockMotion, MicSound};
pub use desktop::{Desktop, Launches, RailUpdates, WindowHandle, WindowIcons, WindowInfo};
pub use providers::{AppWindows, Indicator, LayoutLabel, Status, Workspace, Workspaces};
pub use services::{Color, Services};
