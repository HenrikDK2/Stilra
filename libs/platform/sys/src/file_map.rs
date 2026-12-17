//! Read-only mapping of a data file such as a font, guarded against truncation.
//!
//! The pages stay shared with the page cache, so processes that read the same file share
//! them (PSS) and only touched pages become resident, where reading the file into a buffer
//! makes every byte private heap. A peer or an installer may shrink the file under the
//! mapping; a permanent [`FaultGuard`] then swaps the range for zero pages, as for shared
//! buffers, so reads stay memory safe and see zeros. Replaced files normally arrive as new
//! inodes, which a [`FileStamp`] comparison catches before the old mapping is reused.

use std::{
    ffi::c_void,
    fs::File,
    io,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    ptr, slice,
    sync::atomic::AtomicBool,
};

use crate::{
    fault_guard::FaultGuard,
    syscall::{mmap, munmap},
};

const PROT_READ: i32 = 1;
const MAP_PRIVATE: i32 = 2;

/// What identifies a version of a file without reading it: another inode, size or
/// modification time means other content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    device: u64,
    inode: u64,
    size: u64,
    modified: (i64, i64),
}

impl FileStamp {
    /// The stamp of the file behind an open descriptor.
    pub fn of(file: &File) -> io::Result<Self> {
        let metadata = file.metadata()?;

        Ok(Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            size: metadata.len(),
            modified: (metadata.mtime(), metadata.mtime_nsec()),
        })
    }
}

/// A read-only private mapping of a whole file.
pub struct FileMap {
    base: *mut c_void,
    len: usize,
    stamp: FileStamp,
    /// Set by the fault handler; boxed so its address survives moves of this value.
    faulted: *mut AtomicBool,
    guard: Option<FaultGuard<'static>>,
}

// SAFETY: the mapping is an owned address range read through shared slices only; the fault
// flag is an atomic owned by this value.
unsafe impl Send for FileMap {}

// SAFETY: as above; concurrent reads of the same bytes.
unsafe impl Sync for FileMap {}

impl FileMap {
    /// Map the whole of `file`. Fails for an empty file, an exhausted guard table or a
    /// failed `mmap`; callers then read the file instead.
    pub fn open(file: &File) -> io::Result<Self> {
        let stamp = FileStamp::of(file)?;
        let len = usize::try_from(stamp.size)
            .ok()
            .filter(|&len| len != 0 && len <= isize::MAX as usize)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "empty or huge file"))?;

        // SAFETY: the kernel picks the address; the descriptor is open for the call and the
        // length is the file size just read.
        let base = unsafe {
            mmap(
                ptr::null_mut(),
                len,
                PROT_READ,
                MAP_PRIVATE,
                file.as_raw_fd(),
                0,
            )
        };

        if base as isize == -1 {
            return Err(io::Error::last_os_error());
        }

        let faulted = Box::into_raw(Box::new(AtomicBool::new(false)));
        // SAFETY: `faulted` stays allocated until `Drop`, which ends the guard first.
        let flag: &'static AtomicBool = unsafe { &*faulted };

        match FaultGuard::with_fault(base, len, flag) {
            Ok(guard) => Ok(Self {
                base,
                len,
                stamp,
                faulted,
                guard: Some(guard),
            }),
            Err(error) => {
                // SAFETY: `base` and `len` are the live mapping made above, and no guard
                // refers to the flag.
                unsafe {
                    munmap(base, len);
                    drop(Box::from_raw(faulted));
                }

                Err(error)
            }
        }
    }

    pub fn stamp(&self) -> FileStamp {
        self.stamp
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        false
    }

    /// The file bytes. If the file shrinks or is rewritten in place, the shrunk part reads
    /// as zeros and unmodified private pages may show the new content: callers validate
    /// the bytes they use and treat the file as replaceable only by a new inode.
    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: `base..base + len` stays mapped until `Drop`; a truncation fault swaps
        // the range in place for readable zero pages rather than unmapping it.
        unsafe { slice::from_raw_parts(self.base.cast::<u8>(), self.len) }
    }
}

impl Drop for FileMap {
    fn drop(&mut self) {
        // The guard borrows the flag and the mapping: end it before releasing either.
        drop(self.guard.take());

        // SAFETY: this value owns the mapping and the flag allocation; the guard is gone.
        unsafe {
            munmap(self.base, self.len);
            drop(Box::from_raw(self.faulted));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write};

    fn scratch(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("stilra-file-map-{}-{name}", std::process::id()))
    }

    #[test]
    fn maps_the_file_and_stamps_its_version() {
        let path = scratch("read");
        fs::write(&path, b"stilra font bytes").unwrap();
        let file = File::open(&path).unwrap();
        let map = FileMap::open(&file).unwrap();

        assert_eq!(map.as_bytes(), b"stilra font bytes");
        assert_eq!(map.stamp(), FileStamp::of(&file).unwrap());

        let mut more = fs::OpenOptions::new().append(true).open(&path).unwrap();
        more.write_all(b"!").unwrap();
        assert_ne!(map.stamp(), FileStamp::of(&file).unwrap());
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn empty_files_are_refused() {
        let path = scratch("empty");
        fs::write(&path, b"").unwrap();

        assert!(FileMap::open(&File::open(&path).unwrap()).is_err());
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn truncation_reads_zeros_instead_of_raising_sigbus() {
        let path = scratch("truncate");
        fs::write(&path, vec![0xa5; 3 * 4096]).unwrap();
        let map = FileMap::open(&File::open(&path).unwrap()).unwrap();

        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(0)
            .unwrap();

        assert!(map.as_bytes().iter().all(|&byte| byte == 0));
        drop(map);
        fs::remove_file(&path).unwrap();
    }
}
