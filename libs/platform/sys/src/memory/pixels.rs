//! Private, page-aligned pixel storage. Dropping it returns resident pages directly to Linux.
//!
//! Background jobs may read the pixels through a [`PixelLease`]; any mutable
//! access or drop first asks outstanding leases to finish and waits for them.
//! A device transfer reading the pages holds a [`PixelRead`]; mutable access then
//! moves the owner to a private copy instead of writing under the transfer.
mod pin;
pub use pin::{PixelPin, PixelRead};

use super::{MAP_FAILED, Mapping, mmap};
use std::alloc::{Layout, handle_alloc_error};
use std::ffi::c_void;
use std::io;
use std::ops::{Deref, DerefMut, Range};
use std::sync::{
    Arc, Condvar, Mutex, OnceLock,
    atomic::{AtomicBool, AtomicUsize, Ordering},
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

fn page_size() -> usize {
    // SAFETY: Linux getpagesize has no preconditions and returns a positive size.
    unsafe { getpagesize() as usize }
}

#[derive(Default)]
pub struct PixelMemory {
    map: Option<Arc<Mapping>>,
    /// Most surfaces never lend their pixels to a background reader.
    leases: OnceLock<Arc<Leases>>,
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
/// ```text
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

        crate::vma::name(address, len, c"stilra:pixels");

        Self {
            map: Some(Arc::new(Mapping {
                #[cfg(feature = "test-switches")]
                portable: None,
                base: address as usize,
                len,
                sealed: false,
                faulted: Default::default(),
                read: Default::default(),
                uncached: Default::default(),
                orphaned: Default::default(),
                device_reads: Default::default(),
            })),
            leases: OnceLock::new(),
        }
    }

    /// Fresh storage for a dense image. All pages will be written, so Linux can
    /// use transparent huge pages to reduce the number of first-write faults.
    pub fn for_full_write(len: usize) -> Self {
        let mut pixels = Self::new(len);

        if len >= 2 * 1024 * 1024 {
            // MADV_HUGEPAGE from <asm-generic/mman-common.h>. Only a hint.
            const MADV_HUGEPAGE: i32 = 14;
            // SAFETY: this new private anonymous mapping owns the entire page range.
            unsafe { super::madvise(pixels.as_mut_ptr().cast(), len, MADV_HUGEPAGE) };
        }

        pixels
    }

    /// Bytes of the storage that are resident: mapped pages nobody wrote count nothing.
    pub fn resident_bytes(&self) -> usize {
        let map = self.map.as_ref();
        map.map_or(0, |map| super::resident::bytes(map.base, map.len))
    }

    /// Resizes the mapping, preserving its prefix and returning excess pages on shrink.
    /// Outstanding leases are reclaimed before the mapping can move. A failed resize
    /// leaves the original mapping intact.
    ///
    /// ```text
    /// use stilra_sys::memory::PixelMemory;
    /// let mut pixels = PixelMemory::new(4096);
    /// pixels[0] = 123;
    /// pixels.resize(8192)?;
    /// assert_eq!(pixels[0], 123);
    /// assert_eq!(pixels[4096], 0);
    /// ```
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
            self[old_len..old_page_end].fill(0);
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
        let Some(leases) = self.leases.get() else {
            return;
        };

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
        self.leave_device_reads();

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

#[cfg(test)]
mod tests {
    use super::{PixelMemory, orphaned_pixel_bytes};

    #[test]
    fn readers_share_a_lazy_lease_and_release_before_resize() {
        let mut pixels = PixelMemory::new(4096);
        pixels[0] = 37;
        assert!(pixels.leases.get().is_none());
        let first = pixels.lend(0..1);
        let second = pixels.lend(0..16);
        assert!(std::sync::Arc::ptr_eq(&first.leases, &second.leases));
        drop(first);
        let reader = std::thread::spawn(move || {
            while !second.revoked() {
                std::thread::yield_now();
            }
            assert_eq!(second.bytes()[0], 37);
        });
        pixels.resize(8192).unwrap();
        reader.join().unwrap();
        assert!(!pixels.lend(0..1).revoked());
    }

    /// Copy-on-write orphans pins too, so it runs in a child process: the parent's
    /// orphan counter stays exact for `orphaned_pins_count_until_they_drop`.
    #[test]
    fn writes_during_a_device_read_land_in_fresh_pages() {
        if std::env::var_os("STILRA_PIXEL_READ_TEST_CHILD").is_none() {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "memory::pixels::tests::writes_during_a_device_read_land_in_fresh_pages",
                ])
                .env("STILRA_PIXEL_READ_TEST_CHILD", "1")
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }

        let mut pixels = PixelMemory::new(2 * 4096);
        pixels.fill(1);
        let pin = pixels.pin().unwrap();
        let read = pin.device_read();

        // Every mutable path copies away from the pages the device reads.
        pixels[0] = 9;
        let moved = pixels.pin().unwrap();
        assert_ne!(moved.address(), pin.address());
        // SAFETY: the pin keeps the old pages mapped and initialized.
        let old = unsafe { std::slice::from_raw_parts(pin.address() as *const u8, 2 * 4096) };
        assert!(
            old.iter().all(|byte| *byte == 1),
            "the device's pages changed"
        );
        assert_eq!((pixels[0], pixels[1], pixels[8191]), (9, 1, 1));
        assert_eq!(orphaned_pixel_bytes(), 2 * 4096);

        // Writes through the fresh pages still copy while the read lives: a new import
        // could have been recorded from them meanwhile.
        let second = moved.device_read();
        pixels.fill(4);
        assert_ne!(pixels.pin().unwrap().address(), moved.address());
        drop((second, moved));

        drop(read);
        drop(pin);
        assert_eq!(orphaned_pixel_bytes(), 0);
        let settled = pixels.pin().unwrap().address();
        pixels[0] = 3;
        assert_eq!(
            pixels.pin().unwrap().address(),
            settled,
            "no read: write in place"
        );
    }

    /// Only this test orphans pins in this test binary, so the counter is exact here.
    #[test]
    fn orphaned_pins_count_until_they_drop() {
        let pixels = PixelMemory::new(3 * 4096);
        let pin = pixels.pin().unwrap();
        assert_eq!(orphaned_pixel_bytes(), 0);
        drop(pixels);
        assert_eq!(orphaned_pixel_bytes(), 3 * 4096);
        drop(pin);
        assert_eq!(orphaned_pixel_bytes(), 0);

        let pixels = PixelMemory::new(4096);
        drop(pixels.pin());
        drop(pixels);
        assert_eq!(orphaned_pixel_bytes(), 0);
    }
}
