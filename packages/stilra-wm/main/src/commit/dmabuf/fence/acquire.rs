//! Acquire fences of deferred dma-buf commits live in `wm_window::fence`; their tests need the
//! whole compositor.

pub(crate) use wm_window::fence::{DmabufFenceAcquireStateOps, gate_passed};
