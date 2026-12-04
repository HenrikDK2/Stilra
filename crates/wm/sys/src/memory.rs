use std::{
    ffi::c_void,
    fs::File,
    io,
    os::fd::{AsFd, AsRawFd, FromRawFd},
};
unsafe extern "C" {
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    fn memfd_create(name: *const i8, flags: u32) -> i32;
    fn mmap(
        addr: *mut c_void,
        len: usize,
        prot: i32,
        flags: i32,
        fd: i32,
        offset: i64,
    ) -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> i32;
    fn process_vm_writev(
        pid: i32,
        local: *const IoVec,
        n: usize,
        remote: *const IoVec,
        m: usize,
        flags: usize,
    ) -> isize;
}
#[repr(C)]
#[derive(Copy, Clone, Default)]
struct IoVec {
    ptr: *mut c_void,
    len: usize,
}
pub fn anonymous_file() -> io::Result<File> {
    // SAFETY: name is NUL terminated; successful call returns a fresh fd.
    unsafe {
        let fd = memfd_create(c"wm".as_ptr(), 3);
        if fd < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(File::from_raw_fd(fd))
        }
    }
}
pub fn seal(file: &File) -> io::Result<()> {
    // SAFETY: F_ADD_SEALS takes an integer mask; the file descriptor remains live.
    if unsafe { fcntl(file.as_raw_fd(), 1033, 15i32) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
/// A read-only mapping. Never expose references into client-writable memory.
pub struct Mapping {
    base: usize,
    len: usize,
}
impl Mapping {
    pub fn new(fd: impl AsFd, len: usize) -> io::Result<Self> {
        // SAFETY: kernel chooses address, verifies fd and length. No Rust references are formed.
        let ptr = unsafe { mmap(std::ptr::null_mut(), len, 1, 1, fd.as_fd().as_raw_fd(), 0) };
        if ptr as isize == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            base: ptr as usize,
            len,
        })
    }
    /// Kernel-mediated copy also handles pools truncated by another process without SIGBUS.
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
        let span = |stride: usize| (rows - 1).checked_mul(stride)?.checked_add(width);
        if span(src_stride)
            .and_then(|n| offset.checked_add(n))
            .is_none_or(|n| n > self.len)
            || span(dst_stride).is_none_or(|n| n > dst.len())
        {
            return false;
        }
        // A packed rectangle is one vector. Pin our writable destination pages;
        // the kernel's ordinary user copy reads the potentially truncated source.
        let (width, rows) = if src_stride == width && dst_stride == width {
            (width * rows, 1)
        } else {
            (width, rows)
        };
        let mut target = [IoVec::default(); 32];
        let mut source = target;
        let pid = std::process::id() as i32;
        for first in (0..rows).step_by(target.len()) {
            let count = target.len().min(rows - first);
            for j in 0..count {
                target[j] = IoVec {
                    ptr: dst
                        .as_mut_ptr()
                        .wrapping_add((first + j) * dst_stride)
                        .cast(),
                    len: width,
                };
                source[j] = IoVec {
                    ptr: (self.base + offset + (first + j) * src_stride) as *mut _,
                    len: width,
                };
            }
            // SAFETY: checked spans cover all iovecs. Only the kernel accesses the foreign bytes.
            // dst remains exclusively borrowed and both arrays live until the call returns.
            let copied = unsafe {
                process_vm_writev(pid, source.as_ptr(), count, target.as_ptr(), count, 0)
            };
            if copied < 0 || Some(copied as usize) != width.checked_mul(count) {
                return false;
            }
        }
        true
    }
}
impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: this object uniquely owns this entire mmap range.
        unsafe {
            munmap(self.base as *mut _, self.len);
        }
    }
}

/// Shared output memory. Only the creating process has a writable mapping.
pub struct OutputMemory(Mapping);
impl OutputMemory {
    pub fn new(len: usize) -> io::Result<(Self, File)> {
        let file = anonymous_file()?;
        file.set_len(len as u64)?;
        // SAFETY: fresh memfd, positive length checked by mmap, kernel-selected address.
        let ptr = unsafe { mmap(std::ptr::null_mut(), len, 3, 1, file.as_raw_fd(), 0) };
        if ptr as isize == -1 {
            return Err(io::Error::last_os_error());
        }
        let mapping = Self(Mapping {
            base: ptr as usize,
            len,
        });
        // SAFETY: FUTURE_WRITE protects the existing sole writer, SHRINK and GROW fix the extent.
        if unsafe { fcntl(file.as_raw_fd(), 1033, 0x17i32) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((mapping, file))
    }
    pub fn copy(&mut self, offset: usize, bytes: &[u8]) -> io::Result<()> {
        if offset
            .checked_add(bytes.len())
            .is_none_or(|end| end > self.0.len)
        {
            return Err(io::Error::other("output copy out of range"));
        }
        // SAFETY: mapping is live, writable and size-sealed. No references into it are exposed.
        unsafe {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                (self.0.base + offset) as *mut u8,
                bytes.len(),
            )
        };
        Ok(())
    }
}
