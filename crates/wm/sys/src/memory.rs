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
    fn madvise(addr: *mut c_void, len: usize, advice: i32) -> i32;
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

/// A host may map a wl_shm pool read-write long after the fd was sent.
pub fn shareable_pool(file: &File, end: usize) -> bool {
    const F_GETFL: i32 = 3;
    const F_GET_SEALS: i32 = 1034;
    const O_ACCMODE: i32 = 3;
    const O_RDWR: i32 = 2;
    const STABLE_SIZE: i32 = 0x01 | 0x02; // F_SEAL_SEAL | F_SEAL_SHRINK
    const WRITE_SEALS: i32 = 0x08 | 0x10; // F_SEAL_WRITE | F_SEAL_FUTURE_WRITE

    // SAFETY: both queries take a live descriptor and no pointer arguments.
    let (flags, seals) = unsafe {
        (
            fcntl(file.as_raw_fd(), F_GETFL),
            fcntl(file.as_raw_fd(), F_GET_SEALS),
        )
    };

    flags >= 0
        && flags & O_ACCMODE == O_RDWR
        && seals >= 0
        && seals & STABLE_SIZE == STABLE_SIZE
        && seals & WRITE_SEALS == 0
        && file.metadata().is_ok_and(|m| m.len() >= end as u64)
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
 
    /// Drop local page-table entries after importing a complete client image.
    /// The shared file retains its contents for subsequent commits and other readers.
    pub fn discard_resident_pages(&self) {
        const MADV_DONTNEED: i32 = 4;
        // SAFETY: this live mapping owns the page-aligned address and length.
        unsafe { madvise(self.base as *mut c_void, self.len, MADV_DONTNEED) };
    }

    /// Kernel-mediated copy also handles pools truncated by another process without SIGBUS.
    #[expect(
        clippy::too_many_arguments,
        reason = "quality backlog: group related parameters"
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

/// Size-sealed output mapping. Only write operations are exposed.
pub struct OutputMemory(Mapping);
impl OutputMemory {
    pub fn new(len: usize) -> io::Result<(Self, File)> {
        Self::create(len, 0x17)
    }

    /// libwayland-server maps wl_shm pools read-write, even for XRGB backgrounds.
    pub fn wayland_pool(len: usize) -> io::Result<(Self, File)> {
        Self::create(len, 0x07)
    }

    fn create(len: usize, seals: i32) -> io::Result<(Self, File)> {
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

        // SAFETY: valid descriptor; SHRINK and GROW seal the extent before publication.
        if unsafe { fcntl(file.as_raw_fd(), 1033, seals) } < 0 {
            return Err(io::Error::last_os_error());
        }

        Ok((mapping, file))
    }

    pub fn copy_pixels(&mut self, offset: usize, pixels: &[u32]) {
        assert!(
            offset
                .checked_add(pixels.len())
                .is_some_and(|end| end <= self.0.len / 4)
        );

        // SAFETY: bounds were checked against the sealed extent. The source cannot alias
        // this mapping through this API. No Rust references to peer-writable memory exist.
        unsafe {
            std::ptr::copy_nonoverlapping(
                pixels.as_ptr(),
                (self.0.base as *mut u32).add(offset),
                pixels.len(),
            )
        };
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

mod opaque;
mod pixels;
pub use pixels::PixelMemory;
mod scatter;
pub use opaque::copy_opaque;

/// Blend premultiplied ARGB pixels, preserving the destination's fourth byte.
pub fn blend_argb(dst: &mut [[u8; 4]], src: &[[u8; 4]], background: Option<[u8; 4]>) {
    assert_eq!(src.len(), dst.len());
    let mut processed = 0;

    if src.len() >= 8 && std::is_x86_feature_detected!("avx2") {
        let (source, _) = src.as_chunks::<8>();
        let (target, _) = dst.as_chunks_mut::<8>();

        // SAFETY: runtime detection establishes AVX2 support.
        unsafe { blend_eight(target, source, background) };
        processed = source.len() * 8;
    }

    for (d, p) in dst[processed..].iter_mut().zip(&src[processed..]) {
        let under = background.unwrap_or(*d);
        let a = 255 - u16::from(p[3]);

        for i in 0..3 {
            d[i] = p[i].saturating_add((u16::from(under[i]) * a / 255) as u8);
        }

        d[3] = under[3];
    }
}

#[target_feature(enable = "avx2")]
fn blend_eight(dst: &mut [[[u8; 4]; 8]], src: &[[[u8; 4]; 8]], background: Option<[u8; 4]>) {
    use core::arch::x86_64::*;
    let zero = _mm256_setzero_si256();
    let ones = _mm256_set1_epi16(1);
    let alpha = _mm256_set1_epi32(0xff00_0000u32 as i32);
    let repeat_alpha = _mm256_broadcastsi128_si256(_mm_setr_epi8(
        3, 3, 3, 3, 7, 7, 7, 7, 11, 11, 11, 11, 15, 15, 15, 15,
    ));
    let background = background.map(|p| _mm256_set1_epi32(i32::from_ne_bytes(p)));
    // Exact floor(product / 255) for products up to 255 * 255.
    let scale = |d, inverse| {
        let product = _mm256_mullo_epi16(d, inverse);
        _mm256_srli_epi16::<8>(_mm256_add_epi16(
            _mm256_add_epi16(product, ones),
            _mm256_srli_epi16::<8>(product),
        ))
    };

    for (target, source) in dst.iter_mut().zip(src) {
        // SAFETY: each array covers exactly 32 bytes. Unaligned loads and stores
        // accept any array address, and target is exclusively borrowed.
        unsafe {
            let p = _mm256_loadu_si256(source.as_ptr().cast());
            let under = background.unwrap_or_else(|| _mm256_loadu_si256(target.as_ptr().cast()));
            let inverse =
                _mm256_xor_si256(_mm256_shuffle_epi8(p, repeat_alpha), _mm256_set1_epi8(-1));
            let lo = scale(
                _mm256_unpacklo_epi8(under, zero),
                _mm256_unpacklo_epi8(inverse, zero),
            );
            let hi = scale(
                _mm256_unpackhi_epi8(under, zero),
                _mm256_unpackhi_epi8(inverse, zero),
            );
            let blended = _mm256_adds_epu8(p, _mm256_packus_epi16(lo, hi));
            _mm256_storeu_si256(
                target.as_mut_ptr().cast(),
                _mm256_blendv_epi8(blended, under, alpha),
            );
        }
    }
}

mod fade;
