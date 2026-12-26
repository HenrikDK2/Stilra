//! Preserve partial writes, but expose a new cache only after all cells are valid.
use super::super::effect_pool::CacheImage;

impl CacheImage {
    pub(in crate::vk) fn complete(&self) -> bool {
        self.written && self.coverage.is_empty()
    }

    pub(super) fn record_write(&mut self, offset: [i32; 2], size: [i32; 2]) {
        self.pending = true;
        if !self.written || !self.coverage.is_empty() {
            let width = self.size[0] as usize;
            if self.size == size {
                self.coverage = Vec::new();
            } else {
                if !self.written {
                    self.coverage = vec![false; width * self.size[1] as usize];
                }

                for row in offset[1]..offset[1] + size[1] {
                    let start = row as usize * width + offset[0] as usize;
                    self.coverage[start..start + size[0] as usize].fill(true);
                }

                if self.coverage.iter().all(|cell| *cell) {
                    self.coverage = Vec::new();
                }
            }
        }

        self.written = true;
    }
}
