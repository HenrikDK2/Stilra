//! GPU, surface and frame evidence of `stilra-profile`.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod attribution;
pub mod flows;
pub mod gpu_clients;
pub mod gpu_jobs;
pub mod repaint;
pub mod surface_report;
pub mod trace_counters;

use profile_base::{events, evidence, files, py};
use profile_frames::{analysis, diag_stats};
use profile_proc::resources;
use stilra_json as json;
#[cfg(test)]
use stilra_json::list;
use stilra_json::{num, obj};
