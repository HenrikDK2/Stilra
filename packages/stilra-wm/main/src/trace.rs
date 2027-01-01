//! Compositor trace. Event vocabulary and sink live in `wm_core::trace` and the payload types
//! in `wm_trace_model`; the State-reading frame instants
//! are in `wm_ops_base::trace`.

pub(crate) use wm_ops_base::trace::TraceState;
pub(crate) use wm_trace_model::protocol;
pub use wm_trace_model::{Event, Trace};
