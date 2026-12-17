//! A named anonymous mapping holding a growing run of `Copy` values, unmapped on drop.
//!
//! Address space for the full capacity is reserved up front; pages become resident only as
//! values are pushed, so resident size tracks use and nothing fragments the malloc heap.
use std::ffi::CStr;
use std::marker::PhantomData;
use stilra_sys::syscall::{MAP_ANONYMOUS, MAP_FAILED, MAP_PRIVATE, PROT_READ, PROT_WRITE};

/// `MAP_NORESERVE` from `<asm-generic/mman-common.h>`.
const MAP_NORESERVE: i32 = 0x4000;
const PAGE: usize = 4096;

/// Up to `capacity` values of `T` in one `[anon:<label>]` mapping.
pub struct AnonMap<T: Copy> {
    base: *mut T,
    len: usize,
    bytes: usize,
    marker: PhantomData<T>,
}

// SAFETY: the mapping is exclusively owned, like a `Vec`'s buffer.
unsafe impl<T: Copy + Send> Send for AnonMap<T> {}

impl<T: Copy> AnonMap<T> {
    /// Reserve room for `capacity` values, labelled `label` (`c"stilra:<owner>"`).
    /// `None` when `T` needs more than page alignment or the kernel refuses.
    pub fn new(capacity: usize, label: &'static CStr) -> Option<Self> {
        let bytes = capacity.checked_mul(size_of::<T>())?.next_multiple_of(PAGE);
        if bytes == 0 || align_of::<T>() > PAGE {
            return None;
        }

        // SAFETY: a fresh private anonymous mapping; the result is checked.
        let base = unsafe {
            stilra_sys::syscall::mmap(
                std::ptr::null_mut(),
                bytes,
                PROT_READ | PROT_WRITE,
                MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE,
                -1,
                0,
            )
        };
        if base.addr() == MAP_FAILED {
            return None;
        }

        stilra_sys::vma::name(base, bytes, label);
        Some(Self {
            base: base.cast(),
            len: 0,
            bytes,
            marker: PhantomData,
        })
    }

    /// Append `value`; `false` when the reservation is full.
    pub fn push(&mut self, value: T) -> bool {
        if (self.len + 1) * size_of::<T>() > self.bytes {
            return false;
        }
        // SAFETY: the slot lies inside the mapping, which is zero-filled and writable.
        unsafe { self.base.add(self.len).write(value) };
        self.len += 1;
        true
    }

    pub fn as_slice(&self) -> &[T] {
        // SAFETY: the first `len` slots were written by `push`.
        unsafe { std::slice::from_raw_parts(self.base, self.len) }
    }

    pub fn as_mut_slice(&mut self) -> &mut [T] {
        // SAFETY: as in `as_slice`, and `&mut self` is exclusive.
        unsafe { std::slice::from_raw_parts_mut(self.base, self.len) }
    }

    /// Bytes of touched pages.
    pub fn resident_bytes(&self) -> usize {
        (self.len * size_of::<T>()).next_multiple_of(PAGE)
    }
}

impl<T: Copy> Drop for AnonMap<T> {
    fn drop(&mut self) {
        stilra_sys::vma::unname(self.base.cast());
        // SAFETY: `base` and `bytes` are exactly what `mmap` returned; nothing borrows them.
        unsafe { stilra_sys::syscall::munmap(self.base.cast(), self.bytes) };
    }
}

#[cfg(test)]
mod tests {
    use super::AnonMap;

    #[test]
    fn fills_to_capacity_and_reads_back() {
        let mut map = AnonMap::<u64>::new(512, c"stilra:test").unwrap();
        assert!((0..512).all(|n| map.push(n)));
        assert!(!map.push(1));
        assert_eq!(map.as_slice()[511], 511);
    }
}
