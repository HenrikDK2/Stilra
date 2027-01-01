//! Share worker writes and their completion for one armed slot. Starting a write is
//! `stilra-wm`'s `capture/pace/copy.rs`.

mod complete;
mod picture;
pub use complete::{complete, finish};
pub use picture::picture;

use wm_capture::cursor::Placed;
use std::sync::Arc;
use stilra_sys::{event::Poll, memory::PixelLease};
use wm_capture::{
    damage::FrameDamage,
    jobs::Jobs,
    overlay::Covered,
    target::Target,
};
use wm_core_api::{layout::Rect, pixels::PixelStorage};

/// What one stream's delivery reads, and the worker queue it hands the write to.
pub struct Delivery<'a> {
    pub frame: &'a PixelStorage,
    pub window_pixels: Option<PixelLease>,
    pub offset: usize,
    pub pq: Option<&'a Arc<Vec<u32>>>,
    pub stride: usize,
    pub pointer: Option<&'a Placed>,
    pub locked: bool,
    pub mask: [u8; 4],
    pub exclusion: Option<wm_settings::config::ExcludeMode>,
    pub covered: &'a [Covered],
    pub composed_ns: u64,
    pub jobs: &'a mut Jobs,
    pub poll: &'a Poll,
}

/// A slot write running on the worker, and what `ready` reports once it lands.
pub struct StreamCopy {
    /// State or source changed while this slot was being written; discard its completion.
    pub masked: bool,
    pub live: bool,
    pub index: usize,
    /// The slot's target; a replaced pool makes the result stale.
    pub target: Arc<Target>,
    /// Rectangles the write fills; pending again if it stops early.
    pub damage: FrameDamage,
    pub crop: Rect,
    pub composed_ns: u64,
    /// Main-thread time spent submitting the write.
    pub submit_ns: Option<u64>,
}
