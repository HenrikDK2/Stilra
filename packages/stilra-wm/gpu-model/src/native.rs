//! Native HDR image paths the renderer saw on the previous frame.
use std::collections::HashMap;
use wm_commit_model::hdr_image::Path;

/// Native image paths seen by the previous frame, by surface id.
#[derive(Default)]
pub struct NativeImages {
    /// Path and whether the surface had an SDR shadow.
    pub paths: HashMap<u32, (Path, bool)>,
}

impl NativeImages {
    /// Forgets surfaces whose id `keep` rejects.
    #[inline]
    pub fn retain(&mut self, keep: impl Fn(u32) -> bool) {
        self.paths.retain(|id, _| keep(*id));
    }
}
