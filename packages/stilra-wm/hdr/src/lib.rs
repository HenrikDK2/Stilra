//! HDR images over `State`: which path each one takes to the frame, the pixel-less images of
//! dma-bufs the renderer converts. The half-float reread lives in `wm-commit-pixels`.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
pub mod gpu;
pub mod paths;
pub mod visibility;
