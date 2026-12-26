//! Private, page-aligned pixel storage. Dropping it returns resident pages directly to Linux.
//!
//! Background jobs may read the pixels through a [`PixelLease`]; any mutable
//! access or drop first asks outstanding leases to finish and waits for them.
//! A device transfer reading the pages holds a [`PixelRead`]; mutable access then
//! moves the owner to a private copy instead of writing under the transfer.
mod lease;
mod pin;
use lease::Leases;
pub use lease::{PixelLease, pixel_lease_waits};
pub use pin::{PixelPin, PixelRead};

use super::{MAP_FAILED, Mapping, mmap};
use std::alloc::{Layout, handle_alloc_error};
use std::ffi::c_void;
use std::io;
use std::ops::{Deref, DerefMut, Range};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicUsize, Ordering},
};

/// Bytes of pixel mappings whose owner was dropped or replaced while a [`PixelPin`] (a GPU
/// upload in flight) keeps them mapped.
pub(super) static ORPHANED: AtomicUsize = AtomicUsize::new(0);

/// Mapped bytes of pixel storage no owner holds any more, kept only by pins: the pages
/// still count as `stilra:pixels` in the kernel's maps but in no owner's gauge.
pub fn orphaned_pixel_bytes() -> usize {
    ORPHANED.load(Ordering::Relaxed)
}

const READ_WRITE: i32 = 3;
const MAP_PRIVATE: i32 = 2;
const MAP_ANONYMOUS: i32 = 0x20;
const MREMAP_MAYMOVE: i32 = 1;

unsafe extern "C" {
    fn mremap(address: *mut c_void, old_len: usize, new_len: usize, flags: i32, ...)
    -> *mut c_void;
    fn getpagesize() -> i32;
}

/// Linux base page size in bytes.
pub fn page_size() -> usize {
    // SAFETY: Linux getpagesize has no preconditions and returns a positive size.
    unsafe { getpagesize() as usize }
}

#[derive(Default)]
pub struct PixelMemory {
    map: Option<Arc<Mapping>>,
    /// Most surfaces never lend their pixels to a background reader.
    leases: OnceLock<Arc<Leases>>,
    /// Set on mutable access so callers can check in O(1) without calling `mincore(2)`.
    touched: bool,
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

        crate::vma::name(address, len, c"stilra:pixels");

        Self {
            map: Some(Arc::new(Mapping {
                #[cfg(feature = "test-switches")]
                portable: None,
                base: address as usize,
                lazy: None,
                len,
                sealed: false,
                faulted: Default::default(),
                read: Default::default(),
                uncached: Default::default(),
                orphaned: Default::default(),
                device_reads: Default::default(),
            })),
            leases: OnceLock::new(),
            touched: false,
        }
    }

    /// Fresh storage for a dense image. All pages will be written, so Linux can
    /// use transparent huge pages to reduce the number of first-write faults.
    pub fn for_full_write(len: usize) -> Self {
        let pixels = Self::new(len);

        if let Some(map) = &pixels.map
            && len >= 2 * 1024 * 1024
        {
            // MADV_HUGEPAGE from <asm-generic/mman-common.h>. Only a hint.
            const MADV_HUGEPAGE: i32 = 14;
            // SAFETY: this new private anonymous mapping owns the entire page range.
            unsafe { super::madvise(map.base as *mut c_void, len, MADV_HUGEPAGE) };
        }

        pixels
    }

    /// Whether mutable access has occurred since allocation (O(1), no syscall).
    pub fn touched(&self) -> bool {
        self.touched
    }

    /// Bytes of the storage that are resident: mapped pages nobody wrote count nothing.
    pub fn resident_bytes(&self) -> usize {
        let map = self.map.as_ref();
        map.map_or(0, |map| super::resident::bytes(map.base, map.len))
    }

    /// Resizes the mapping, preserving its prefix and returning excess pages on shrink.
    /// Outstanding leases are reclaimed before the mapping can move. A failed resize
    /// leaves the original mapping intact.
    pub fn resize(&mut self, len: usize) -> io::Result<()> {
        let layout = Layout::array::<u8>(len).map_err(io::Error::other)?;

        if self.len() == len {
            return Ok(());
        }

        if self.map.is_none() || len == 0 {
            *self = Self::new(len);
            return Ok(());
        }

        self.reclaim();

        let Some(map) = self.map.as_mut().and_then(Arc::get_mut) else {
            return Err(io::Error::other("pixels are pinned"));
        };

        if map.device_reads.load(Ordering::Acquire) != 0 {
            return Err(io::Error::other("pixels are being read by a device"));
        }

        let old_len = map.len;

        // SAFETY: this mapping owns the anonymous range, no leases remain, and the
        // new length fits a Rust slice. MAYMOVE permits relocation without a fixed address.
        let address = unsafe { mremap(map.base as *mut c_void, old_len, len, MREMAP_MAYMOVE) };

        if address as usize == MAP_FAILED {
            return Err(io::Error::last_os_error());
        }

        if address.is_null() {
            handle_alloc_error(layout);
        }

        crate::vma::unname(map.base as *const c_void);
        crate::vma::name(address, len, c"stilra:pixels");
        map.base = address as usize;
        map.len = len;

        if old_len < len {
            let old_page_end = old_len.next_multiple_of(page_size()).min(len);
            // New pages are empty. Clear the part that may share the old trailing page.
            if old_len < old_page_end {
                self[old_len..old_page_end].fill(0);
            }
        }

        Ok(())
    }

    /// Lend `range` of the pixels to another thread until the lease drops.
    ///
    /// Panics when `range` is outside the storage.
    pub fn lend(&self, range: Range<usize>) -> PixelLease {
        assert!(range.start <= range.end && range.end <= self.len());

        let base = self.map.as_ref().map_or(0, |map| map.base) + range.start;
        let leases = self.leases.get_or_init(Arc::default).clone();
        leases.live.fetch_add(1, Ordering::Relaxed);

        PixelLease {
            base,
            len: range.len(),
            leases,
        }
    }

    /// Copy-on-write: while a device may read the pages through a [`PixelRead`], move
    /// this owner to fresh pages holding the same bytes, so the coming CPU write never
    /// races the transfer. The pins keep the old pages, counted as orphaned, until the
    /// device is done. Runs after `reclaim`, so no lease still points at the old pages.
    fn leave_device_reads(&mut self) {
        let Some(map) = &self.map else {
            return;
        };

        if map.device_reads.load(Ordering::Acquire) == 0 {
            return;
        }

        let len = map.len;
        let mut fresh = Self::new(len);
        let new = fresh.map.take().expect("nonempty pixels map");

        // SAFETY: both mappings are live, `len` bytes long and distinct; the device only
        // reads the old pages and no lease or writer borrows either one.
        unsafe {
            std::ptr::copy_nonoverlapping(map.base as *const u8, new.base as *mut u8, len);
        }

        let old = self.map.replace(new);

        // As in `Drop`: the pins of the in-flight transfer still hold the old pages.
        if let Some(old) = old
            && Arc::strong_count(&old) > 1
        {
            ORPHANED.fetch_add(old.len, Ordering::Relaxed);
            old.orphaned.store(true, Ordering::Release);
        }
    }

    /// Ask live leases to finish and block until all have dropped.
    fn reclaim(&self) {
        if let Some(leases) = self.leases.get() {
            leases.reclaim();
        }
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
        self.leave_device_reads();

        let Some(map) = &mut self.map else {
            return &mut [];
        };

        self.touched = true;
        // SAFETY: the exclusive borrow covers this private writable mapping and its full
        // extent, and `reclaim` waited until no lease reads it.
        unsafe { std::slice::from_raw_parts_mut(map.base as *mut u8, map.len) }
    }
}

impl Drop for PixelMemory {
    /// Unmapping waits for every lease, so no reader outlives the pages.
    fn drop(&mut self) {
        self.reclaim();

        // Pins exist only through this owner, so none appears after the check. A pin that
        // drops right after it leaves this drop to free the pages, which subtracts again.
        if let Some(map) = &self.map
            && Arc::strong_count(map) > 1
        {
            ORPHANED.fetch_add(map.len, Ordering::Relaxed);
            map.orphaned.store(true, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests;
