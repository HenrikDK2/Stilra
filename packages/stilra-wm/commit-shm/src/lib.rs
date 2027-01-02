//! Shm commit behaviour over `State`: digests, settled frames, warm copies and holds.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
pub mod digest;
pub mod holds;
pub mod settled;
pub mod shm_warm;
