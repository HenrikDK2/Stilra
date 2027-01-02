//! Window-level behaviour over `State`: construction, outputs, explicit sync and its fences,
//! the overview scene, companions and the portal client.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod companions;
pub mod fence;
pub mod init;
pub mod outline;
pub mod outputs;
pub mod overview;
pub mod picker_outputs;
pub mod quiet;
pub mod screenshot;
pub mod seat;
pub mod spawn;
pub mod surface_outputs;
pub mod syncobj;
