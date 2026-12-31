//! Rebuild of the report artifacts and capture scores of `stilra-profile`.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod report;
pub mod scores;

use profile_base::{events, evidence, files, py};
use profile_frames::{analysis, diag_stats, glance};
use profile_gpu::{attribution, gpu_clients, repaint};
use profile_memory::{memory, memory_components, memory_diagnostics, memory_tree};
use profile_proc::resources;
use profile_stacks::{idle_budget, idle_motion, stacks, work};
use profile_symbols::{addr2line, diagnostics};
use profile_trace::{extras, gauges, services, session_segments, trace};
use stilra_json as json;
use stilra_json::obj;
