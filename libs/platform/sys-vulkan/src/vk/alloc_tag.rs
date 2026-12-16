//! Per-category ledger of live device allocations, so profiles can attribute heap usage.
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Why an allocation exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Scanout,
    ClientImport,
    ShmUpload,
    RenderTargets,
    Staging,
    Cursor,
    Other,
}

const COUNT: usize = 7;

impl Category {
    pub const ALL: [Category; COUNT] = [
        Category::Scanout,
        Category::ClientImport,
        Category::ShmUpload,
        Category::RenderTargets,
        Category::Staging,
        Category::Cursor,
        Category::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Scanout => "scanout",
            Category::ClientImport => "client import",
            Category::ShmUpload => "shm upload",
            Category::RenderTargets => "render targets",
            Category::Staging => "staging",
            Category::Cursor => "cursor",
            Category::Other => "other",
        }
    }
}

/// Live bytes per category plus the handle table that lets frees find their category.
pub(super) struct Ledger {
    bytes: [AtomicUsize; COUNT],
    live: Mutex<Vec<(usize, Category, usize)>>,
}

impl Ledger {
    pub(super) const fn new() -> Self {
        Self {
            bytes: [const { AtomicUsize::new(0) }; COUNT],
            live: Mutex::new(Vec::new()),
        }
    }

    pub(super) fn record(&self, handle: usize, category: Category, size: usize) {
        if handle == 0 {
            return;
        }
        let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        live.push((handle, category, size));
        self.bytes[category as usize].fetch_add(size, Relaxed);
    }

    pub(super) fn release(&self, handle: usize) {
        let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = live.iter().position(|entry| entry.0 == handle) {
            let (_, category, size) = live.swap_remove(at);
            self.bytes[category as usize].fetch_sub(size, Relaxed);
        }
    }

    pub(super) fn bytes(&self) -> [usize; COUNT] {
        std::array::from_fn(|index| self.bytes[index].load(Relaxed))
    }
}

static LEDGER: Ledger = Ledger::new();

pub(super) fn record(handle: super::Handle, category: Category, size: u64) {
    LEDGER.record(handle as usize, category, size as usize);
}

pub(super) fn release(handle: super::Handle) {
    LEDGER.release(handle as usize);
}

/// Live tagged allocation bytes per category.
/// ```
/// for (category, bytes) in stilra_sys_vulkan::vk::tagged_memory() {
///     println!("{}: {bytes}", category.label());
/// }
/// ```
pub fn tagged_memory() -> [(Category, usize); COUNT] {
    let bytes = LEDGER.bytes();
    std::array::from_fn(|index| (Category::ALL[index], bytes[index]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alloc_and_free_balance_per_category() {
        let ledger = Ledger::new();
        ledger.record(1, Category::Scanout, 100);
        ledger.record(2, Category::Staging, 40);
        ledger.record(3, Category::Staging, 2);
        let bytes = ledger.bytes();
        assert_eq!(bytes[Category::Scanout as usize], 100);
        assert_eq!(bytes[Category::Staging as usize], 42);
        ledger.release(2);
        ledger.release(2);
        assert_eq!(ledger.bytes()[Category::Staging as usize], 2);
        ledger.release(1);
        ledger.release(3);
        assert_eq!(ledger.bytes(), [0; COUNT]);
    }

    #[test]
    fn reused_handles_and_null_are_accounted_once() {
        let ledger = Ledger::new();
        ledger.record(0, Category::Other, 9);
        ledger.record(7, Category::ClientImport, 5);
        ledger.release(7);
        ledger.record(7, Category::ShmUpload, 6);
        let bytes = ledger.bytes();
        assert_eq!(bytes[Category::ClientImport as usize], 0);
        assert_eq!(bytes[Category::ShmUpload as usize], 6);
        assert_eq!(bytes[Category::Other as usize], 0);
    }
}
