//! Entry points for this crate's allocation tests and microbenchmarks.

use crate::fence_budget::FenceBudget;
use crate::result::{VK_SUCCESS, VK_TIMEOUT, check, check_wait, export_sync_file};
use std::hint::black_box;

/// The per-submission result checks on their success path.
pub fn check_success() -> bool {
    check(black_box(VK_SUCCESS), "vkQueueSubmit").is_ok()
        && check_wait(black_box(VK_SUCCESS), "vkWaitForFences").is_ok()
}

/// A fence bound shrinking after a timeout and recovering.
#[derive(Default)]
pub struct Fence(FenceBudget);

impl Fence {
    /// One timeout and one signalled wait.
    pub fn step(&self) -> u64 {
        self.0.record(black_box(VK_TIMEOUT));
        let wedged = self.0.timeout();
        self.0.record(black_box(VK_SUCCESS));
        wedged + self.0.timeout()
    }
}

/// A `SYNC_FD` export of work that has already signalled, which opens no descriptor.
pub fn export_signalled() -> bool {
    // SAFETY: the export writes the already-signalled sentinel and transfers no descriptor.
    let fd = unsafe {
        export_sync_file(|fd| {
            *fd = black_box(-1);
            VK_SUCCESS
        })
    };
    matches!(fd, Ok(None))
}
