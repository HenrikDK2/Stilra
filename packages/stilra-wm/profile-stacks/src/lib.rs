//! Stack, idle and pixel-work analysis of `stilra-profile`.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod idle_budget;
pub mod idle_dispatch;
pub mod idle_motion;
pub mod stack_windows;
pub mod stacks;
pub mod work;

use profile_base::{events, evidence, files, progress, py, tally};
use profile_frames::{analysis, spanmap};
use profile_proc::resources;
use profile_symbols::{addr2line, diagnostics, idle_symbols, perf};
use stilra_json as json;
use stilra_json::{list, num, obj};
