//! Memory attribution of `stilra-profile`: mappings, owners, allocation sites and diagnostics.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod memory;
pub mod memory_components;
pub mod memory_diagnostics;
pub mod memory_tree;

use profile_base::{events, files, py};
use profile_proc::resources;
use profile_symbols::{addr2line, perf, symbol_modules};
use stilra_json as json;
#[cfg(test)]
use stilra_json::list;
use stilra_json::{num, obj};
