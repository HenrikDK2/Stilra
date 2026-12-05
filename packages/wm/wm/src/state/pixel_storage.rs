/// Keep the kernel's destination page-aligned for packed shm copies.
#[derive(Default)]
pub struct PixelStorage {
    bytes: stilra_sys::memory::PixelMemory,
    region: std::ops::Range<usize>,
}

impl PixelStorage {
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
