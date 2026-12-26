//! Surface destruction can release its image without starting another frame.
use super::Canvas;

impl Canvas {
    /// Whether `id` currently holds an ordinary uploaded or render-target texture.
    pub fn has_texture(&self, id: u32) -> bool {
        self.textures.contains_key(&id)
    }

    /// Whether `id` was recently bound for direct dma-buf sampling via `Uploads::dmabuf`.
    pub fn dmabuf_sampled(&self, id: u32) -> bool {
        self.dmabufs.is_sampled(id)
    }

    /// Keeps the image of texture `from` as `to`, replacing what `to` held. Returns
    /// false, changing nothing, when `from` has no finished image: none at all, one whose
    /// frame was never submitted, or one that commits still wait for.
    pub fn move_texture(&mut self, from: u32, to: u32) -> bool {
        if self.commit_pending(from) || self.created.contains(&from) {
            return false;
        }

        let Some(texture) = self.textures.remove(&from) else {
            return false;
        };

        if from != to {
            self.discard_texture(to);
            self.created.retain(|&id| id != to);
        }
        self.textures.insert(to, texture);

        true
    }

    /// Removes an obsolete surface image and its pending uploads. Resources used by
    /// the current recording stay retired until its submitted work completes or the
    /// unsubmitted recording is reset. A confirmed submission needs no further frame.
    pub fn discard_texture(&mut self, id: u32) {
        self.remove_texture(id);
        self.dmabufs.forget_sampled(id);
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
