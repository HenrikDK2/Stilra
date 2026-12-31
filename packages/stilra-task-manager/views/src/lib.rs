//! Task manager UI view state, layout, table/tree, performance series, popups, and input.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod app;
pub mod columns;
pub mod input;
pub mod layout;
pub mod motion;
pub mod performance;
pub mod popup;
pub mod table;

pub use app::{App, DEFAULT_SIZE, Hit, LEVELS, Request, level};
pub use layout::Layout;
pub use popup::{Dialog, Item, Menu};
pub use stilra_app::ui::icon::DEFAULT_THEME;
pub use task_core::{NICE, Selection, actions, actions::Action, format};
pub use task_metrics as metrics;
pub use task_metrics::{Key, Process, Scope, Snapshot};
