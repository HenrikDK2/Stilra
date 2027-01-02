//! A surface's pixels from its client buffer: dma-buf import and lease, shm copies, lazy
//! (GPU-only) content, resampling, and the corner radii read from them.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
pub mod corner_key;
pub mod dmabuf;
pub mod fast;
pub mod hdr_import;
pub mod lazy;
pub mod lazy_leave;
pub mod scaled;
pub mod shm;
pub mod shm_copy;
pub mod shm_gpu;
pub mod shm_restore;

use wm_core_api::damage::Damage;
use wm_core_api::layout::Rect;
use wm_core_api::pixels::PixelStorage;
use wm_state::{State, Surface};
