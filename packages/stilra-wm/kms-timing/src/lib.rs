//! Device-free KMS time: repaint pacing from vblank and VRR flip completions
//! ([`timing`]) and the simulated display's GPU time ([`gpu_model`]).

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod gpu_model;
pub mod timing;
