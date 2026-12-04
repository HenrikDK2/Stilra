//! Private, page-aligned pixel storage. Dropping it returns resident pages directly to Linux.
use super::{Mapping, mmap};
use std::alloc::{Layout, handle_alloc_error};
use std::ops::{Deref, DerefMut};

const READ_WRITE: i32 = 3;
const MAP_PRIVATE: i32 = 2;
const MAP_ANONYMOUS: i32 = 0x20;

#[derive(Default)]
pub struct PixelMemory(Option<Mapping>);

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

        Self(Some(Mapping {
            base: address as usize,
            len,
        }))
    }
}

impl Deref for PixelMemory {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        let Some(map) = &self.0 else { return &[] };

        // SAFETY: the initialized mapping stays live for this borrow and is private to this owner.
        unsafe { std::slice::from_raw_parts(map.base as *const u8, map.len) }
    }
}

impl DerefMut for PixelMemory {
    fn deref_mut(&mut self) -> &mut [u8] {
        let Some(map) = &mut self.0 else {
            return &mut [];
        };

        // SAFETY: the exclusive borrow covers this private writable mapping and its full extent.
        unsafe { std::slice::from_raw_parts_mut(map.base as *mut u8, map.len) }
    }
}
