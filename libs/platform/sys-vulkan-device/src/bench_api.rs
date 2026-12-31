//! Entry points for this crate's allocation tests and microbenchmarks.

use crate::Device;
use crate::alloc_tag::Ledger;
use stilra_sys_vulkan_api::vk::Category;

/// An allocation ledger holding `live` allocations, as a session with many windows does.
pub struct Allocations {
    ledger: Ledger,
    live: usize,
    next: usize,
}

impl Allocations {
    pub fn new(live: usize) -> Self {
        let ledger = Ledger::new();
        for handle in 1..=live {
            ledger.record(handle, Category::ALL[0], 4096, 256);
        }
        Self {
            ledger,
            live,
            next: 1,
        }
    }

    /// Frees the oldest allocation and makes a new one.
    pub fn churn(&mut self) -> usize {
        self.ledger.release(self.next);
        self.ledger
            .record(self.next + self.live, Category::ALL[0], 4096, 256);
        self.next += 1;
        self.next
    }
}

/// The empty submission whose sync_file paces a frame, on lavapipe.
pub struct Submit(Device);

impl Submit {
    /// `None` without a Vulkan device.
    pub fn open() -> Option<Self> {
        let mut submit = Self(Device::open(0).ok()?);
        // Record the buffer and settle on the slots that steady state reuses.
        for _ in 0..64 {
            submit.step()?;
        }
        Some(submit)
    }

    pub fn step(&mut self) -> Option<()> {
        self.0.submit().ok().map(drop)
    }
}
