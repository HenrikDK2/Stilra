/// Keep the kernel's destination page-aligned for packed shm copies.
#[derive(Default)]
pub struct PixelStorage {
    bytes: stilra_sys::memory::PixelMemory,
    region: std::ops::Range<usize>,
}

impl PixelStorage {
    /// Resident bytes, as the kernel charges them: a profiler gauge of the mapped length
    /// counts storage that was sized but never written (sampled dma-buf fallbacks).
    pub(crate) fn resident_bytes(&self) -> usize {
        self.bytes.resident_bytes()
    }

    pub(crate) fn new(len: usize) -> Self {
        Self {
            bytes: stilra_sys::memory::PixelMemory::new(len),
            region: 0..len,
        }
    }

    pub(crate) fn output(len: usize) -> Self {
        Self {
            bytes: stilra_sys::memory::PixelMemory::new(len + 4095),
            region: 0..len,
        }
    }

    /// Reuses resident pages when the next draw repaints the entire output.
    pub(crate) fn resize_for_repaint(&mut self, len: usize) {
        if self.bytes.resize(len + 4095).is_err() {
            *self = Self::output(len);
        }

        self.region = 0..len;
    }

    /// Reclaims readers and retains only the pages needed for a full surface copy.
    pub(crate) fn resize_for_full_overwrite(&mut self, len: usize) {
        if self.bytes.resize(len).is_err() {
            *self = Self::new(len);
        }

        self.region = 0..len;
    }

    /// Pins the pages for a device that reads the storage after it is freed or
    /// replaced, with the byte offset of the visible region inside them.
    pub(crate) fn pin(&self) -> Option<(stilra_sys::memory::PixelPin, usize)> {
        self.bytes.pin().map(|pin| (pin, self.region.start))
    }

    /// Let a background copy read the pixels; the next mutable access waits for it.
    pub(crate) fn lend(&self) -> stilra_sys::memory::PixelLease {
        self.bytes.lend(self.region.clone())
    }

    /// Match the source page offset at the first visible output pixel.
    pub(crate) fn align_view(&mut self, destination: usize, source: usize) {
        let start = source.wrapping_sub(destination) % 4096;

        if start != self.region.start {
            let len = self.region.len();
            self.bytes.copy_within(self.region.clone(), start);
            self.region = start..start + len;
        }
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
