//! Cooperative read leases for [`super::PixelMemory`].
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

/// Count of live leases and the owner's request to have the pixels back.
#[derive(Default)]
pub(super) struct Leases {
    pub(super) live: AtomicUsize,
    pub(super) revoked: AtomicBool,
    lock: Mutex<()>,
    /// Signalled when `live` drops to zero.
    released: Condvar,
}

impl Leases {
    /// Ask live leases to finish and block until all have dropped.
    pub(super) fn reclaim(&self) {
        if self.live.load(Ordering::Acquire) == 0 {
            return;
        }

        self.revoked.store(true, Ordering::Relaxed);
        let guard = self.lock.lock().unwrap();
        let _guard = self
            .released
            .wait_while(guard, |_| self.live.load(Ordering::Acquire) != 0)
            .unwrap();
        self.revoked.store(false, Ordering::Relaxed);
    }
}

/// Read access to part of a [`super::PixelMemory`] from another thread.
///
/// The owner cannot write or free the pixels while a lease lives; it waits.
/// Long readers check [`PixelLease::revoked`] between chunks and stop early
/// when the owner wants to write.
pub struct PixelLease {
    pub(super) base: usize,
    pub(super) len: usize,
    pub(super) leases: Arc<Leases>,
}

impl PixelLease {
    pub fn bytes(&self) -> &[u8] {
        if self.len == 0 {
            return &[];
        }

        // SAFETY: the range lies inside the owner's live mapping (checked in `lend`). The
        // owner neither writes nor unmaps it before this lease drops: mutable access and
        // drop wait in `reclaim` until `live` is zero, and `lend` borrows the owner so no
        // writer borrow existed at creation.
        unsafe { std::slice::from_raw_parts(self.base as *const u8, self.len) }
    }

    /// The owner is waiting to write: finish soon and drop the lease.
    pub fn revoked(&self) -> bool {
        self.leases.revoked.load(Ordering::Relaxed)
    }
}

impl Drop for PixelLease {
    fn drop(&mut self) {
        if self.leases.live.fetch_sub(1, Ordering::Release) == 1 {
            // Take the lock so the owner cannot miss the wake between its check and wait.
            let _guard = self.leases.lock.lock().unwrap();
            self.leases.released.notify_all();
        }
    }
}
