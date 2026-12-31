//! Shared helpers of `stilra-profile`: capture files, events, evidence envelopes and host facts.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod events;
pub mod evidence;
pub mod files;
pub mod host;
pub mod ordered;
pub mod progress;
pub mod py;
pub mod tally;

use stilra_json as json;
#[cfg(any(test, feature = "test-support"))]
use stilra_json::list;
use stilra_json::{num, obj};
