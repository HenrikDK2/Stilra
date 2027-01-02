//! Client image buffers below `wm`: shm buffers with their budgets and row copies
//! ([`shm`]), dma-bufs with their validation, CPU copies and Y'CbCr decode ([`dmabuf`]),
//! single-pixel buffers ([`SolidPixel`]), the color representation a surface asks for
//! ([`representation`]) and surface values that wait for a commit ([`staged`]). No `wm`
//! types and no `State`: the root answers the protocol requests and hands these
//! damage, scratch and retained pixels.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
#![forbid(unsafe_code)]

pub mod dmabuf;
pub mod representation;
pub mod shm;
pub mod staged;
pub mod trace;

/// Inline premultiplied BGRA of a single-pixel buffer, independent of shm and its pools.
pub struct SolidPixel(pub [u8; 4]);
