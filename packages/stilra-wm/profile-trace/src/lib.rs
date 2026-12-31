//! Merged trace, recorded segments, sidecars and gauges of `stilra-profile`.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod extras;
pub mod gauges;
pub mod services;
pub mod session_segments;
pub mod trace;

use profile_base::{events, evidence, files, host, py};
use profile_frames::{diag_stats, spanmap};
use profile_gpu::{attribution, flows, gpu_clients, repaint, trace_counters};
#[cfg(test)]
use profile_memory::memory_components;
#[cfg(test)]
use profile_proc::proc;
use profile_proc::resources;
use profile_stacks::work;
#[cfg(test)]
use profile_symbols::addr2line;
use stilra_json as json;
#[cfg(test)]
use stilra_json::list;
use stilra_json::{num, obj};
