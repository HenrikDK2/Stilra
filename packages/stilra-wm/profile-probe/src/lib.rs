//! Profiler probe sink for the compositor: trace instants, spans and the app-id
//! record that every area emits into. Counters and rings only: no `State`, no
//! surfaces, no `wm` dependency, so crates split out of `wm` can record evidence.
//! Readers of compositor state (dumps, evidence, reports) stay in `wm::profile`.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#![forbid(unsafe_code)]

pub mod app_ids;
pub mod motion;
pub mod surfaces;
