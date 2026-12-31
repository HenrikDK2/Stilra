//! perf output, ELF symbols and command diagnostics of `stilra-profile`.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod addr2line;
pub mod diagnostics;
pub mod idle_symbols;
pub mod perf;
pub mod perf_symbols;
pub mod symbol_modules;

use profile_base::{host, progress, py, tally};
use stilra_json as json;
use stilra_json::{list, obj};
