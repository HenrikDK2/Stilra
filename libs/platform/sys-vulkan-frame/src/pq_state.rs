use super::staging::Staging;
use super::texture::Texture;
use std::collections::HashMap;

/// One surface's ten-bit target and its host copy.
pub struct Read {
    pub target: Texture,
    pub staging: Staging,
    /// Recording that copied the target into `staging`, until taken.
    pub recording: Option<u64>,
    /// That recording was submitted.
    pub submitted: bool,
    pub initialized: bool,
}

/// Ten-bit copies by surface id, and replaced ones the in-flight frame may use.
#[derive(Default)]
pub struct PqReads {
    pub reads: HashMap<u32, Read>,
    pub retired: Vec<Read>,
}

impl PqReads {
    /// The recording `recording` was submitted: its copies land when it completes.
    #[inline]
    pub fn submitted(&mut self, recording: u64) {
        for read in self.reads.values_mut() {
            read.initialized = true;
            read.submitted |= read.recording == Some(recording);
        }
    }

    /// Frees replaced copies. Call only after the previous frame completed.
    #[inline]
    pub fn reap(&mut self) {
        self.reads.retain(|_, read| read.initialized);
        self.retired.clear();
    }

    /// Drops the copy of surface `id`; an in-flight frame keeps it until it completes.
    #[inline]
    pub fn forget(&mut self, id: u32) {
        self.retired.extend(self.reads.remove(&id));
    }
}
