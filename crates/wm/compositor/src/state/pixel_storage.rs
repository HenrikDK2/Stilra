/// Keep the kernel's destination page-aligned for packed shm copies.
#[derive(Default)]
pub struct PixelStorage {
    bytes: Vec<u8>,
    region: std::ops::Range<usize>,
}

impl PixelStorage {
    pub(crate) fn new(len: usize) -> Self {
        let bytes = vec![0; len + 4095];
        let start = bytes.as_ptr().align_offset(4096);

        Self {
            bytes,
            region: start..start + len,
        }
    }

    pub(crate) fn packed(len: usize) -> Self {
        Self {
            bytes: vec![0; len],
            region: 0..len,
        }
    }

    /// Match the source page offset at the first visible output pixel.
    pub(crate) fn align_view(&mut self, dst: usize, src: usize) {
        let start = (self.bytes.as_ptr().align_offset(4096) + src.wrapping_sub(dst) % 4096) % 4096;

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
