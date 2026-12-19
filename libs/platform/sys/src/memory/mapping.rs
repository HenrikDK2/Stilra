//! Read-only shared mappings of client files.

use super::{
    F_GET_SEALS, F_GETFL, F_SEAL_SHRINK, IoVec, MADV_DONTNEED, MAP_FAILED, MAP_SHARED, O_ACCMODE,
    PROT_READ, ROWS_PER_COPY, fcntl, madvise, mmap, munmap, scatter,
};

use std::{
    ffi::c_void,
    fs::File,
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

/// `O_WRONLY` from `<asm-generic/fcntl.h>`.
const O_WRONLY: i32 = 1;

/// Backing state for a read-only pool mapping whose `mmap()` is deferred until the
/// first CPU read so zero-copy `udmabuf` pools never enter the compositor's VMA table.
pub(super) struct LazyMap {
    fd: Arc<File>,
    addr: OnceLock<Option<usize>>,
}

/// A client mapping was read since the last [`take_pool_read`].
static ANY_READ: AtomicBool = AtomicBool::new(false);

/// Whether any [`Mapping`] was read since the last call. Readers leave the file's pages
/// in this process's page tables; the owner of the mappings uses this to time a release
/// ([`Mapping::take_read`], [`Mapping::discard_resident_pages`]).
///
/// ```
/// use stilra_sys::memory::{Mapping, anonymous_file, take_pool_read};
/// let file = anonymous_file().unwrap();
/// file.set_len(4096).unwrap();
/// let map = Mapping::new(&file, 4096).unwrap();
/// assert!(!map.take_read());
/// assert!(map.copy_rows(0, 4, &mut [0; 4], 4, 4, 1));
/// assert!(take_pool_read() && map.take_read() && !map.take_read());
/// assert!(map.copy_rows(0, 4, &mut [0; 4], 4, 4, 1));
/// map.discard_resident_pages();
/// assert!(!map.take_read());
/// ```
pub fn take_pool_read() -> bool {
    // A plain load keeps the idle loop from dirtying the cache line every turn.
    ANY_READ.load(Relaxed) && ANY_READ.swap(false, Relaxed)
}

/// A read-only mapping of a file another process may write or truncate.
///
/// Unsealed bytes are only accessed through raw pointers or the kernel. A file
/// sealed against shrinking to at least the mapped length cannot SIGBUS, so
/// [`Mapping::image`] lends its bytes as untrusted pixel data.
pub struct Mapping {
    /// Only private benchmark fixtures on hosts without process_vm support retain a file.
    #[cfg(feature = "test-switches")]
    pub(super) portable: Option<File>,
    /// Start address of the mapping, or 0 while lazily unmapped.
    pub(super) base: usize,
    /// Present for mappings created with [`Mapping::lazy`]; maps on first CPU read.
    pub(super) lazy: Option<LazyMap>,
    /// Mapped length in bytes.
    pub(super) len: usize,
    /// The file is sealed against shrinking and covers the whole mapping.
    pub(super) sealed: bool,
    /// A guarded read replaced this mapping after SIGBUS; no reader may accept it again.
    pub(super) faulted: AtomicBool,
    /// Read since the last `take_read` or full discard: pages may be resident here.
    pub(super) read: AtomicBool,
    /// The file refused `RWF_NOWAIT` reads; see `read_cached`.
    pub(super) uncached: AtomicBool,
    /// Pixel storage only: the owner let go while a pin kept the pages, which count in
    /// [`super::orphaned_pixel_bytes`] until this drops.
    pub(super) orphaned: AtomicBool,
    /// Pixel storage only: live [`super::PixelRead`]s, device transfers that may be
    /// reading the pages. Shared so a read never extends the mapping's own lifetime.
    pub(super) device_reads: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

#[repr(C)]
struct FileSystemStatus {
    kind: i64,
    rest: [i64; 14],
}

unsafe extern "C" {
    fn fstatfs(fd: i32, buffer: *mut FileSystemStatus) -> i32;
}

/// Filesystems whose page faults and reads complete without a remote peer:
/// tmpfs and memfd, ramfs, hugetlbfs, ext2/3/4, xfs, btrfs, f2fs, overlayfs, zfs and bcachefs.
const LOCAL_FILE_SYSTEMS: [i64; 10] = [
    0x0102_1994,
    0x8584_58f6,
    0x9584_58f6,
    0xEF53,
    0x5846_5342,
    0x9123_683E,
    0xF2F5_2010,
    0x794c_7630,
    0x2fc1_2fc1,
    0xca45_1a4e,
];

/// The `f_type` magic of the filesystem that holds `fd`.
pub fn file_system(fd: std::os::fd::BorrowedFd<'_>) -> std::io::Result<i64> {
    let mut status = FileSystemStatus {
        kind: 0,
        rest: [0; 14],
    };

    // SAFETY: fd is live and status is writable storage for a Linux statfs.
    if unsafe { fstatfs(fd.as_raw_fd(), &mut status) } != 0 {
        return Err(std::io::Error::last_os_error());
    }

    Ok(status.kind)
}

/// Whether `fd` is a regular file or memfd on a filesystem that cannot stall a
/// reader on another process (FUSE, NFS and pipes are refused).
///
/// ```
/// use stilra_sys::memory::{anonymous_file, mappable_pool_file};
/// assert!(mappable_pool_file(&anonymous_file().unwrap()));
/// let (reader, _writer) = std::io::pipe().unwrap();
/// assert!(!mappable_pool_file(&reader));
/// ```
pub fn mappable_pool_file(fd: impl AsFd) -> bool {
    let fd = fd.as_fd();
    let mut status = FileSystemStatus {
        kind: 0,
        rest: [0; 14],
    };

    // SAFETY: fd is live and status is writable storage for a Linux statfs.
    let known = unsafe { fstatfs(fd.as_raw_fd(), &mut status) } == 0;
    let regular = fd.try_clone_to_owned().is_ok_and(|owned| {
        std::fs::File::from(owned)
            .metadata()
            .is_ok_and(|meta| meta.is_file())
    });

    known && regular && LOCAL_FILE_SYSTEMS.contains(&status.kind)
}

impl Mapping {
    pub fn new(fd: impl AsFd, len: usize) -> io::Result<Self> {
        let mut map = map_shared(fd.as_fd().as_raw_fd(), len, PROT_READ)?;
        map.sealed = size_sealed(fd.as_fd(), len);

        #[cfg(feature = "test-switches")]
        if super::portable::enabled() && mappable_pool_file(&fd) {
            map.portable = Some(File::from(fd.as_fd().try_clone_to_owned()?));
        }

        Ok(map)
    }

    /// Create a read-only pool mapping whose `mmap()` is deferred until the first CPU read.
    ///
    /// Eagerly validates `len > 0` and that `fd` is open for reading so protocol errors
    /// still surface at `wl_shm.create_pool` / `wl_shm_pool.resize` time, while zero-copy
    /// `udmabuf` clients incur zero compositor VMAs or RSS/PSS.
    pub fn lazy(fd: Arc<File>, len: usize) -> io::Result<Self> {
        // PERF: Defer `mmap()` until the first CPU read so zero-copy `udmabuf`
        // SHM pools never enter the compositor's VMA/page tables.
        if len == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "pool size must be positive",
            ));
        }

        // SAFETY: F_GETFL takes a live descriptor and no pointer arguments.
        let flags = unsafe { fcntl(fd.as_raw_fd(), F_GETFL) };
        if flags < 0 {
            return Err(io::Error::last_os_error());
        }
        if flags & O_ACCMODE == O_WRONLY {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "pool fd is not readable",
            ));
        }

        let sealed = size_sealed(fd.as_fd(), len);

        #[cfg(feature = "test-switches")]
        let portable = if super::portable::enabled() && mappable_pool_file(&*fd) {
            Some(File::from(fd.as_fd().try_clone_to_owned()?))
        } else {
            None
        };

        Ok(Self {
            #[cfg(feature = "test-switches")]
            portable,
            base: 0,
            lazy: Some(LazyMap {
                fd,
                addr: OnceLock::new(),
            }),
            len,
            sealed,
            faulted: AtomicBool::new(false),
            read: AtomicBool::new(false),
            uncached: AtomicBool::new(false),
            orphaned: AtomicBool::new(false),
            device_reads: Default::default(),
        })
    }

    /// Whether this mapping currently has a live `mmap()` VMA in this process.
    pub fn is_mapped(&self) -> bool {
        self.mapped_base().is_some()
    }

    /// Returns the mapped base address if already mapped, without triggering `mmap()`.
    pub(super) fn mapped_base(&self) -> Option<usize> {
        if self.base != 0 {
            return Some(self.base);
        }

        self.lazy.as_ref()?.addr.get().copied().flatten()
    }

    /// Returns the mapped base address, performing the deferred `mmap()` on first CPU read.
    pub(super) fn ensure_mapped(&self) -> Option<usize> {
        if self.base != 0 {
            return Some(self.base);
        }

        let lazy = self.lazy.as_ref()?;
        *lazy
            .addr
            .get_or_init(|| map_shared_addr(lazy.fd.as_raw_fd(), self.len, PROT_READ).ok())
    }

    /// Borrow `rows` rows of `row_bytes` at `stride` from `offset` in a sealed file.
    ///
    /// The slice runs from the first byte of the first row to the last byte of
    /// the last row. Returns `None` for unsealed files and rectangles that do
    /// not fit; callers then copy through [`Mapping::copy_rows`]. The owner may
    /// still write the bytes, so readers must tolerate torn pixels.
    ///
    /// ```text
    /// use stilra_sys::memory::{Mapping, anonymous_file, seal_size};
    /// let file = anonymous_file().unwrap();
    /// file.set_len(64).unwrap();
    /// assert!(Mapping::new(&file, 64).unwrap().image(0, 16, 8, 4).is_none());
    /// seal_size(&file).unwrap();
    /// let map = Mapping::new(&file, 64).unwrap();
    /// assert_eq!(map.image(8, 16, 8, 4).map(<[u8]>::len), Some(56));
    /// assert!(map.image(16, 16, 8, 4).is_none());
    /// ```
    pub fn image(
        &self,
        offset: usize,
        stride: usize,
        row_bytes: usize,
        rows: usize,
    ) -> Option<&[u8]> {
        if !self.sealed || rows == 0 || row_bytes == 0 {
            return None;
        }

        let span = rectangle_span(rows, stride, row_bytes)?;
        offset.checked_add(span).filter(|end| *end <= self.len)?;
        let base = self.ensure_mapped()?;
        self.note_read();

        // SAFETY: the range lies inside this live read-only mapping and the
        // shrink seal keeps every page backed, so reads cannot fault. Another
        // process may write the bytes concurrently; u8 has no invalid values
        // and the bytes are treated as untrusted pixels, never as Rust state.
        Some(unsafe { std::slice::from_raw_parts((base + offset) as *const u8, span) })
    }

    /// Whether [`Mapping::image`] can lend this file's bytes.
    pub fn sealed(&self) -> bool {
        self.sealed
    }

    /// Logical byte length of the pool, regardless of whether a [`Mapping::lazy`]
    /// VMA has been mapped into this process yet.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the logical byte length of this pool is zero.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Mapped bytes, including any pages that have yet to become resident.
    /// Returns 0 while a [`Mapping::lazy`] pool has not been mapped for CPU reads.
    pub fn mapped_bytes(&self) -> usize {
        if self.is_mapped() { self.len } else { 0 }
    }

    /// Record a read through this mapping; every reader calls it before touching pages.
    pub(super) fn note_read(&self) {
        self.read.store(true, Relaxed);
        ANY_READ.store(true, Relaxed);
    }

    /// Reject replacement pages even when a different concurrent reader faulted.
    pub(super) fn readable(&self) -> bool {
        !self.faulted.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Whether the file refused an `RWF_NOWAIT` read, so copies no longer ask for one.
    pub fn cached_reads_refused(&self) -> bool {
        self.uncached.load(Relaxed)
    }

    /// Non-consuming observation of the sweep flag. A recent read does not prove residency.
    pub fn recently_read(&self) -> bool {
        self.read.load(Relaxed)
    }

    /// Whether the mapping was read since the last call or full discard.
    pub fn take_read(&self) -> bool {
        self.read.swap(false, Relaxed)
    }

    /// Drop local page-table entries after importing a complete client image.
    /// The shared file retains its contents for subsequent commits and other readers.
    pub fn discard_resident_pages(&self) {
        self.read.store(false, Relaxed);
        self.discard_idle_pages();
    }

    /// Drop local page-table entries while keeping reads recorded since a
    /// caller's last `take_read`. A concurrent reader can fault pages again
    /// after the discard and needs to be seen by the next sweep.
    ///
    /// ```
    /// use stilra_sys::memory::{Mapping, anonymous_file, seal_size};
    /// let file = anonymous_file().unwrap();
    /// file.set_len(4096).unwrap();
    /// seal_size(&file).unwrap();
    /// let map = Mapping::new(&file, 4096).unwrap();
    /// assert!(!map.take_read());
    /// let image = map.image(0, 4, 4, 1).unwrap();
    /// map.discard_idle_pages();
    /// assert_eq!(image[0], 0);
    /// assert!(map.take_read());
    /// ```
    pub fn discard_idle_pages(&self) {
        if let Some(base) = self.mapped_base() {
            // SAFETY: this live mapping owns the page-aligned address and length.
            unsafe { madvise(base as *mut c_void, self.len, MADV_DONTNEED) };
        }
    }

    /// Copy `rows` rows of `width` bytes from `offset` in the mapping into `dst`.
    ///
    /// Returns false when either rectangle does not fit or the kernel copies
    /// fewer bytes. The kernel-mediated copy also handles pools truncated by
    /// another process without SIGBUS.
    #[expect(
        clippy::too_many_arguments,
        reason = "public API shared with the compositor's shm and dma-buf import paths"
    )]
    pub fn copy_rows(
        &self,
        offset: usize,
        src_stride: usize,
        dst: &mut [u8],
        dst_stride: usize,
        width: usize,
        rows: usize,
    ) -> bool {
        if rows == 0 || width == 0 {
            return true;
        }

        if !self.readable() {
            return false;
        }

        let source_end =
            rectangle_span(rows, src_stride, width).and_then(|span| offset.checked_add(span));
        if source_end.is_none_or(|end| end > self.len) {
            eprintln!(
                "SHM source out of range: pool={} offset={offset} \
                 stride={src_stride} width={width} rows={rows}",
                self.len
            );
            return false;
        }

        let target_span = rectangle_span(rows, dst_stride, width);

        if target_span.is_none_or(|span| span > dst.len()) {
            eprintln!(
                "SHM destination too small: len={} stride={dst_stride} width={width} rows={rows}",
                dst.len()
            );
            return false;
        }

        // A packed rectangle is one vector. Pin our writable destination pages;
        // the kernel's ordinary user copy reads the potentially truncated source.
        let (width, rows) = if src_stride == width && dst_stride == width {
            (width * rows, 1)
        } else {
            (width, rows)
        };

        #[cfg(feature = "test-switches")]
        if let Some(file) = &self.portable {
            self.note_read();
            return (0..rows).all(|row| {
                let start = row * dst_stride;
                super::portable::read(
                    file,
                    offset + row * src_stride,
                    &mut dst[start..start + width],
                )
            }) && self.readable();
        }

        let Some(base) = self.ensure_mapped() else {
            return false;
        };

        self.note_read();

        let mut target = [IoVec::default(); ROWS_PER_COPY];
        let mut source = target;

        for first in (0..rows).step_by(target.len()) {
            let count = target.len().min(rows - first);

            for j in 0..count {
                let row = first + j;
                target[j] = IoVec {
                    ptr: dst.as_mut_ptr().wrapping_add(row * dst_stride).cast(),
                    len: width,
                };
                source[j] = IoVec {
                    ptr: (base + offset + row * src_stride) as *mut _,
                    len: width,
                };
            }

            // SAFETY: checked spans cover all iovecs. Only the kernel accesses the foreign bytes.
            // dst remains exclusively borrowed and both arrays live until the call returns.
            if !unsafe { scatter::copy_vectors(&source[..count], &target[..count], width * count) }
            {
                return false;
            }
        }

        self.readable()
    }
}

/// Bytes from the first byte of the first row to the last byte of the last row.
pub(super) fn rectangle_span(rows: usize, stride: usize, width: usize) -> Option<usize> {
    (rows - 1).checked_mul(stride)?.checked_add(width)
}

/// Map `len` bytes of `fd` shared at a kernel-chosen address, returning its base address.
fn map_shared_addr(fd: RawFd, len: usize, protection: i32) -> io::Result<usize> {
    // SAFETY: kernel chooses address, verifies fd and length. No Rust references are formed.
    let ptr = unsafe { mmap(std::ptr::null_mut(), len, protection, MAP_SHARED, fd, 0) };

    if ptr.addr() == MAP_FAILED {
        return Err(io::Error::last_os_error());
    }

    Ok(ptr as usize)
}

/// Map `len` bytes of `fd` shared at a kernel-chosen address.
pub(super) fn map_shared(fd: RawFd, len: usize, protection: i32) -> io::Result<Mapping> {
    let base = map_shared_addr(fd, len, protection)?;

    Ok(Mapping {
        #[cfg(feature = "test-switches")]
        portable: None,
        base,
        lazy: None,
        len,
        sealed: false,
        faulted: AtomicBool::new(false),
        read: AtomicBool::new(false),
        uncached: AtomicBool::new(false),
        orphaned: AtomicBool::new(false),
        device_reads: Default::default(),
    })
}

/// Seals only accumulate, so a shrink seal seen once holds for the file's life.
pub(crate) fn size_sealed(fd: BorrowedFd<'_>, len: usize) -> bool {
    // SAFETY: the query takes a live descriptor and no pointer arguments.
    let seals = unsafe { fcntl(fd.as_raw_fd(), F_GET_SEALS) };

    seals >= 0
        && seals & F_SEAL_SHRINK != 0
        && fd.try_clone_to_owned().is_ok_and(|fd| {
            File::from(fd)
                .metadata()
                .is_ok_and(|m| m.len() >= len as u64)
        })
}

impl Drop for Mapping {
    fn drop(&mut self) {
        if self.orphaned.load(std::sync::atomic::Ordering::Acquire) {
            super::pixels::ORPHANED.fetch_sub(self.len, Relaxed);
        }

        if let Some(base) = self.mapped_base() {
            crate::vma::unname(base as *const _);

            // SAFETY: this object uniquely owns this entire mmap range.
            unsafe {
                munmap(base as *mut _, self.len);
            }
        }
    }
}

#[cfg(test)]
mod lazy_tests {
    use super::*;
    use std::os::unix::fs::FileExt;

    #[test]
    fn lazy_mapping_stays_unmapped_until_first_cpu_read() {
        let file = Arc::new(super::super::anonymous_file().unwrap());
        file.set_len(8192).unwrap();
        file.write_all_at(&[42u8; 64], 0).unwrap();

        let map = Mapping::lazy(file.clone(), 8192).unwrap();
        assert!(!map.is_mapped(), "lazy mapping must not mmap on creation");
        assert_eq!(map.mapped_bytes(), 0);
        // Zero-copy fd use and idle discard never trigger mmap.
        assert_eq!(file.metadata().unwrap().len(), 8192);
        map.discard_idle_pages();
        assert!(!map.is_mapped());

        // First CPU read lazily maps and returns the exact bytes.
        let mut out = [0u8; 64];
        assert!(map.copy_rows(0, 64, &mut out, 64, 64, 1));
        assert!(map.is_mapped());
        assert_eq!(map.mapped_bytes(), 8192);
        assert_eq!(out, [42u8; 64]);
    }

    #[test]
    fn lazy_mapping_rejects_empty_pool_eagerly() {
        let file = Arc::new(super::super::anonymous_file().unwrap());
        assert!(Mapping::lazy(file, 0).is_err());
    }
}
