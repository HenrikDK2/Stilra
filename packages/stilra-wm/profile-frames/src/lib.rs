//! Frame and commit diagnosis of `stilra-profile`: span map, window statistics and rules.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod analysis;
pub mod diag_stats;
pub mod episodes;
pub mod glance;
pub mod rule_text;
pub mod rules;
pub mod rules_global;
pub mod spanmap;

use profile_base::{events, host, ordered, py, tally};
#[cfg(test)]
use profile_memory::memory;
use stilra_json as json;
use stilra_json::{num, obj};
