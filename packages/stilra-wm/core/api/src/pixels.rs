//! Output pixel storage: page-aligned shm copies and PQ output scanlines.

use std::{
    ops::{Index, IndexMut, Range},
    sync::Arc,
};

use stilra_sys_display::drm::DumbMapping;

/// Keep the kernel's destination page-aligned for packed shm copies.
#[derive(Default)]
pub struct PixelStorage {
    bytes: stilra_sys::memory::PixelMemory,
    region: std::ops::Range<usize>,
}

impl From<stilra_sys::memory::PixelMemory> for PixelStorage {
    fn from(bytes: stilra_sys::memory::PixelMemory) -> Self {
        Self {
            region: 0..bytes.len(),
            bytes,
        }
    }
}

impl PixelStorage {
    /// Resident bytes, as the kernel charges them: a profiler gauge of the mapped length
    /// counts storage that was sized but never written (sampled dma-buf fallbacks).
    pub fn resident_bytes(&self) -> usize {
        self.bytes.resident_bytes()
    }

    /// Whether mutable access has occurred since allocation (O(1), no syscall).
    pub fn touched(&self) -> bool {
        self.bytes.touched()
    }

    pub fn new(len: usize) -> Self {
        stilra_sys::memory::PixelMemory::new(len).into()
    }

    pub fn output(len: usize) -> Self {
        Self {
            bytes: stilra_sys::memory::PixelMemory::new(len + 4095),
            region: 0..len,
        }
    }

    /// Size of the entire mapping, including rows outside a surface viewport.
    pub fn backing_len(&self) -> usize {
        self.bytes.len()
    }

    /// Select contiguous rows without moving the underlying pages. Pinning
    /// and background readers use this same offset.
    pub fn select_region(&mut self, region: Range<usize>) -> Range<usize> {
        assert!(region.start <= region.end && region.end <= self.bytes.len());
        std::mem::replace(&mut self.region, region)
    }

    /// Reclaims readers and retains only the pages needed for a full surface copy.
    pub fn resize_for_full_overwrite(&mut self, len: usize) {
        if self.bytes.resize(len).is_err() {
            *self = Self::new(len);
        }

        self.region = 0..len;
    }

    /// Pins the pages for a device that reads the storage after it is freed or
    /// replaced, with the byte offset of the visible region inside them.
    pub fn pin(&self) -> Option<(stilra_sys::memory::PixelPin, usize)> {
        self.bytes.pin_region(self.region.clone())
    }

    /// Let a background copy read the pixels; the next mutable access waits for it.
    pub fn lend(&self) -> stilra_sys::memory::PixelLease {
        self.bytes.lend(self.region.clone())
    }
}

impl std::ops::Deref for PixelStorage {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes[self.region.clone()]
    }
}

impl std::ops::DerefMut for PixelStorage {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.bytes[self.region.clone()]
    }
}

/// PQ output storage. The renderer addresses one logical scanline at a time.
pub enum Pixels {
    Memory(Arc<Vec<u32>>),
    /// A KMS output before its scanout target exists (no CPU copy of the frame).
    Pending,
    Scanout {
        map: DumbMapping<'static>,
        width: usize,
        stride: usize,
    },
}

impl Index<Range<usize>> for Pixels {
    type Output = [u32];

    fn index(&self, range: Range<usize>) -> &[u32] {
        let Self::Memory(words) = self else {
            unreachable!("scanout is write-only")
        };

        &words[range]
    }
}

impl IndexMut<Range<usize>> for Pixels {
    fn index_mut(&mut self, range: Range<usize>) -> &mut [u32] {
        match self {
            Self::Memory(words) => &mut Arc::make_mut(words)[range],
            Self::Scanout { map, width, stride } => {
                let x = range.start % *width;
                let start = range.start / *width * *stride + x;
                assert!(range.len() <= *width - x);
                &mut map.words_mut()[start..start + range.len()]
            }
            Self::Pending => unreachable!("missing scanout target"),
        }
    }
}

impl<'a> IntoIterator for &'a Pixels {
    type Item = &'a u32;
    type IntoIter = std::slice::Iter<'a, u32>;

    fn into_iter(self) -> Self::IntoIter {
        let Pixels::Memory(words) = self else {
            unreachable!("only headless dumps pixels")
        };

        words.iter()
    }
}
