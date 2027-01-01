//! Which surfaces keep GPU resources, and the queue that compacts one hidden image.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use stilra_sys_dmabuf::pool::Background;
use wm_core_api::pixels::PixelStorage;
use wm_output::scale::surface::Placement;

/// One hidden image resampled to its shown size.
pub struct Snapshot {
    pub id: u32,
    pub generation: (u64, u64),
    pub placement: Placement,
    pub pixels: PixelStorage,
}

/// A dedicated queue with at most one lease. Cancellation precedes the
/// worker join on renderer loss, even if the source remains mapped.
#[derive(Default)]
pub struct Snapshots {
    pub cancel: Option<Arc<AtomicBool>>,
    pub worker: Option<Background<Option<Snapshot>>>,
    pub done: Vec<Option<Snapshot>>,
}

impl Snapshots {
    #[inline]
    pub fn busy(&self) -> bool {
        self.cancel.is_some()
    }

    #[inline]
    pub fn cancel(&self) {
        if let Some(flag) = &self.cancel {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for Snapshots {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Per-frame surface membership for GPU resources.
#[derive(Default)]
pub struct Retention {
    /// Mapped surface id and whether its ordinary texture must survive.
    pub mapped: Vec<(u32, bool)>,
    pub parked: Option<u32>,
    pub snapshots: Snapshots,
}

impl Retention {
    #[inline]
    pub fn preserve(&mut self, id: u32) {
        self.parked = None;
        if let Ok(index) = self.mapped.binary_search_by_key(&id, |&(key, _)| key) {
            self.mapped[index].1 = true;
        }
    }

    /// Damage and native path history survive even if the texture does not.
    #[inline]
    pub fn texture(&self, id: u32) -> Option<bool> {
        self.mapped
            .binary_search_by_key(&id, |&(key, _)| key)
            .ok()
            .map(|index| self.mapped[index].1)
    }
}
