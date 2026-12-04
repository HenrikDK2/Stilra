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
    pub fn pixels(&mut self) -> &mut [u32] {
        // SAFETY: mmap is page-aligned. Size seals cover the complete slice, FUTURE_WRITE
        // excludes other writers, and the exclusive borrow covers its entire lifetime.
        unsafe { std::slice::from_raw_parts_mut(self.0.base as *mut u32, self.0.len / 4) }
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

/// Interpolate opaque RGB pixels with an eight-bit fractional weight.
pub fn fade(dst: &mut [u32], old: &[u32], new: &[u32], t: u32) {
    assert!(t <= 256 && dst.len() == old.len() && old.len() == new.len());
    let mut processed = 0;
    if std::is_x86_feature_detected!("avx2") {
        let chunks = dst.as_chunks_mut::<8>().0;
        // SAFETY: runtime detection establishes AVX2 support.
        unsafe { fade_eight(chunks, old.as_chunks().0, new.as_chunks().0, t) };
        processed = chunks.len() * 8;
    }
    for ((dst, &a), &b) in dst[processed..]
        .iter_mut()
        .zip(&old[processed..])
        .zip(&new[processed..])
    {
        let rb = ((a & 0xff00ff) * (256 - t) + (b & 0xff00ff) * t) >> 8 & 0xff00ff;
        let g = ((a & 0xff00) * (256 - t) + (b & 0xff00) * t) >> 8 & 0xff00;
        *dst = 0xff000000 | rb | g;
    }
}

#[target_feature(enable = "avx2")]
fn fade_eight(dst: &mut [[u32; 8]], old: &[[u32; 8]], new: &[[u32; 8]], t: u32) {
    use core::arch::x86_64::*;
    let t = _mm256_set1_epi16(t as i16);
    let mix = |a, b| {
        let delta = _mm256_mullo_epi16(_mm256_sub_epi16(b, a), t);
        _mm256_add_epi16(_mm256_slli_epi16::<8>(a), delta)
    };
    let mask = _mm256_set1_epi16(255);
    for ((dst, old), new) in dst.iter_mut().zip(old).zip(new) {
        // SAFETY: each array covers exactly 32 bytes. Unaligned loads and stores
        // accept any array address, and dst is exclusively borrowed.
        unsafe {
            let a = _mm256_loadu_si256(old.as_ptr().cast());
            let b = _mm256_loadu_si256(new.as_ptr().cast());
            let rb = mix(_mm256_and_si256(a, mask), _mm256_and_si256(b, mask));
            let ga = mix(_mm256_srli_epi16::<8>(a), _mm256_srli_epi16::<8>(b));
            let out = _mm256_or_si256(_mm256_srli_epi16::<8>(rb), _mm256_andnot_si256(mask, ga));
            _mm256_storeu_si256(dst.as_mut_ptr().cast(), out);
        }
    }
}
