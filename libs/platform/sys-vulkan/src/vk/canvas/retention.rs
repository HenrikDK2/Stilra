//! Surface destruction can release its image without starting another frame.
use super::Canvas;

impl Canvas {
    /// Removes an obsolete surface image and its pending uploads. Resources used by
    /// the current recording stay retired until its submitted work completes or the
    /// unsubmitted recording is reset. A confirmed submission needs no further frame.
    pub fn discard_texture(&mut self, id: u32) {
        self.remove_texture(id);
        self.retired_pixels.extend(
            self.pixels
                .remove(&id)
                .filter(|pixels| pixels.recorded(self.recording)),
        );
        self.commit_discard(id);
        self.pq_reads.forget(id);

        if self.slot.confirmed() {
            self.retired.clear();
            self.retired_pixels.clear();
            self.pq_reads.reap();
        }
    }
}
