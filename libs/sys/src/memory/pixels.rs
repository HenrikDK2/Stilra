//! Private, page-aligned pixel storage. Dropping it returns resident pages directly to Linux.
//!
//! Background jobs may read the pixels through a [`PixelLease`]; any mutable
//! access or drop first asks outstanding leases to finish and waits for them.
use super::{Mapping, mmap};
use std::alloc::{Layout, handle_alloc_error};
use std::ops::{Deref, DerefMut, Range};
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

const READ_WRITE: i32 = 3;
const MAP_PRIVATE: i32 = 2;
const MAP_ANONYMOUS: i32 = 0x20;

#[derive(Default)]
pub struct PixelMemory {
    map: Option<Mapping>,
    /// Live leases of these pixels.
    leases: Arc<Leases>,
}

/// Count of live leases and the owner's request to have the pixels back.
#[derive(Default)]
struct Leases {
    live: AtomicUsize,
    revoked: AtomicBool,
    lock: Mutex<()>,
    /// Signalled when `live` drops to zero.
    released: Condvar,
}

/// Read access to part of a [`PixelMemory`] from another thread.
///
/// The owner cannot write or free the pixels while a lease lives; it waits.
/// Long readers check [`PixelLease::revoked`] between chunks and stop early
/// when the owner wants to write.
///
/// ```
/// use stilra_sys::memory::PixelMemory;
///
/// let mut pixels = PixelMemory::new(4096);
/// let lease = pixels.lend(0..16);
/// let reader = std::thread::spawn(move || lease.bytes().iter().map(|b| *b as u32).sum::<u32>());
/// assert_eq!(reader.join().unwrap(), 0);
/// pixels[0] = 1; // waits for leases, none left
/// ```
pub struct PixelLease {
    base: usize,
    len: usize,
    leases: Arc<Leases>,
}

impl PixelMemory {
    pub fn new(len: usize) -> Self {
        if len == 0 {
            return Self::default();
        }

        let layout = Layout::array::<u8>(len).expect("pixel buffer too large");
        // SAFETY: Linux allocates a fresh, zero-filled anonymous private mapping, readable and
        // writable. Its extent fits a Rust slice. Mapping owns it until the last borrow ends.
        let address = unsafe {
            mmap(
                std::ptr::null_mut(),
                len,
                READ_WRITE,
                MAP_PRIVATE | MAP_ANONYMOUS,
                -1,
                0,
            )
        };

        if address.is_null() || address as isize == -1 {
            handle_alloc_error(layout);
        }

        Self {
            map: Some(Mapping {
                base: address as usize,
                len,
            }),
            leases: Arc::default(),
        }
    }

    /// Lend `range` of the pixels to another thread until the lease drops.
    ///
    /// Panics when `range` is outside the storage.
    pub fn lend(&self, range: Range<usize>) -> PixelLease {
        assert!(range.start <= range.end && range.end <= self.len());

        let base = self.map.as_ref().map_or(0, |map| map.base) + range.start;
        let leases = self.leases.clone();
        leases.live.fetch_add(1, Ordering::Relaxed);

        PixelLease {
            base,
            len: range.len(),
            leases,
        }
    }

    /// Ask live leases to finish and block until all have dropped.
    fn reclaim(&self) {
        let leases = &self.leases;

        if leases.live.load(Ordering::Acquire) == 0 {
            return;
        }

        leases.revoked.store(true, Ordering::Relaxed);
        let guard = leases.lock.lock().unwrap();
        let _guard = leases
            .released
            .wait_while(guard, |_| leases.live.load(Ordering::Acquire) != 0)
            .unwrap();
        leases.revoked.store(false, Ordering::Relaxed);
    }
}

impl Deref for PixelMemory {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        let Some(map) = &self.map else { return &[] };

        // SAFETY: the initialized mapping stays live for this borrow; leases only read it.
        unsafe { std::slice::from_raw_parts(map.base as *const u8, map.len) }
    }
}

impl DerefMut for PixelMemory {
    fn deref_mut(&mut self) -> &mut [u8] {
        self.reclaim();

        let Some(map) = &mut self.map else {
            return &mut [];
        };

        // SAFETY: the exclusive borrow covers this private writable mapping and its full
        // extent, and `reclaim` waited until no lease reads it.
        unsafe { std::slice::from_raw_parts_mut(map.base as *mut u8, map.len) }
    }
}

impl Drop for PixelMemory {
    /// Unmapping waits for every lease, so no reader outlives the pages.
    fn drop(&mut self) {
        self.reclaim();
    }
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
