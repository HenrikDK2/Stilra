//! Dma-buf commit behaviour over `State`: held buffers, their release and explicit-sync release points.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
pub mod commit;
pub mod held;
pub mod release;
pub mod renderer_damage;
pub mod sampled_mode;
pub mod sampled_surface;
pub mod scanout;
pub mod syncobj_release;
