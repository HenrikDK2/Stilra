//! What damage propagation through blurred backdrops keeps between frames.
use std::collections::HashSet;
use wm_core_api::layout::Rect;
use wm_effects::History;

#[derive(Default)]
pub struct Propagation {
    pub history: History,
    /// Output areas that changed under whatever lies above their surface.
    pub changes: Vec<(u32, Rect)>,
    /// Exact partial dependencies already scheduled, in the same scene stack.
    pub scheduled: HashSet<(u32, [i32; 4])>,
    pub open: Vec<Rect>,
    pub uncovered: Vec<Rect>,
    /// Sources whose complete current tile received dirty and stale coverage.
    pub full_tiles: Vec<u32>,
    /// Sorted source IDs with damage committed before an output placement exists.
    pub unplaced: Vec<u32>,
}

impl Propagation {
    /// Frames Vulkan does not compose (direct scanout, resized target) drop pending changes.
    #[inline]
    pub fn clear(&mut self) {
        self.changes.clear();
        self.scheduled.clear();
        self.full_tiles.clear();
        self.unplaced.clear();
    }

    /// Destroyed sources cannot be revealed by a later composition.
    #[inline]
    pub fn forget(&mut self, id: u32) {
        if let Ok(index) = self.unplaced.binary_search(&id) {
            self.unplaced.remove(index);
        }
    }
}
