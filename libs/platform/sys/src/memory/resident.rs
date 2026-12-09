//! Resident size of a mapping, for memory gauges that must match kernel RSS.

use std::ffi::c_void;

unsafe extern "C" {
    fn mincore(address: *mut c_void, len: usize, pages: *mut u8) -> i32;
    fn getpagesize() -> i32;
}

/// Bytes of the page-aligned mapping at `base` whose pages are in memory; `len` when
/// the kernel cannot say. A mapped page that was never written counts nothing.
pub(super) fn bytes(base: usize, len: usize) -> usize {
    // SAFETY: getpagesize has no preconditions.
    let page = unsafe { getpagesize() } as usize;

    if len == 0 || page == 0 {
        return 0;
    }

    let mut pages = vec![0_u8; len.div_ceil(page)];
    // SAFETY: the caller owns the mapping `base..base + len`, and `pages` holds one byte
    // per page of it, which is all mincore writes.
    let status = unsafe { mincore(base as *mut c_void, len, pages.as_mut_ptr()) };

    if status != 0 {
        return len;
    }

    let resident = pages.iter().filter(|state| **state & 1 != 0).count();

    (resident * page).min(len)
}

#[cfg(test)]
mod tests {
    use crate::memory::PixelMemory;

    #[test]
    fn untouched_pixel_pages_are_not_resident() {
        let mut pixels = PixelMemory::new(64 * 4096);
        assert_eq!(pixels.resident_bytes(), 0);

        pixels[..3 * 4096].fill(7);
        // Transparent huge pages may back more than the touched range.
        assert!(pixels.resident_bytes() >= 3 * 4096);
        assert!(pixels.resident_bytes() <= pixels.len());
        assert_eq!(PixelMemory::default().resident_bytes(), 0);
    }
}
