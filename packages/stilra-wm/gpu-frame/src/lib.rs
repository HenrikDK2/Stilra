//! The GPU frame: composing it, its dma-buf imports, direct scanout and recovery
//! after a lost device.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
pub mod compose;
pub mod direct;
pub mod dmabuf;
pub mod dumb;
pub mod dump;
pub mod fallback;
pub mod frame_loop;
pub mod frame_plan;
pub mod hdr_direct;
pub mod hdr_submit;
pub mod kms;
pub mod lost;
pub mod offscreen;
pub mod options;
pub mod plane_lease;
pub mod scanout;
pub mod shm_holds;
pub mod staging;
pub mod start;
pub mod underlay;

#[cfg(test)]
mod planes_tests;
