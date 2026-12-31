//! Process, session and resource sampling of `stilra-profile` from `/proc` and `/sys`.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod drm;
pub mod gpu_state;
pub mod metadata;
pub mod proc;
pub mod resources;
pub mod session;

use profile_base::{host, py};
use stilra_json as json;
use stilra_json::{num, obj};
