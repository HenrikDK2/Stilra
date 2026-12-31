//! Task manager composition root: Wayland runtime, process control, and integration tests.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

extern crate self as stilra_task_manager;

pub use task_core::{
    Key, MAX_TARGETS, NICE, SAMPLE_NS, Selection, Target, actions, error, format, protected,
    restricted, stat_fields, stat_identity, validate_request,
};

#[doc(hidden)]
pub mod bench_api;
mod runtime;
#[cfg(test)]
mod tests;

pub(crate) use actions::Action;
#[cfg(test)]
pub(crate) use std::collections::BTreeSet;
#[cfg(test)]
pub(crate) use stilra_app::{Size, ui::TextEdit, wl::KeyMods};
pub(crate) use task_metrics as metrics;
pub(crate) use task_metrics::{Process, Scope, Snapshot};
pub(crate) use task_paint as paint;
pub(crate) use task_views::{App, DEFAULT_SIZE, Hit, Layout, Request, motion, performance, popup};
#[cfg(test)]
pub(crate) use task_views::{Item, Menu, table};

pub use runtime::run;
