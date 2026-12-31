//! Surface destruction can release its image without starting another frame.
use super::{Area, Canvas};

impl Canvas {
    /// Whether `id` currently holds an ordinary uploaded or render-target texture.
    #[inline]
    pub fn has_texture(&self, id: u32) -> bool {
        self.textures.contains_key(&id)
    }

    /// Whether `id` was recently bound for direct dma-buf sampling via `Uploads::dmabuf`.
    #[inline]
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
impl Canvas {
    /// Whether commits of texture `id` wait for the next frame's upload.
    #[inline]
    pub fn commit_pending(&self, id: u32) -> bool {
        self.commits.pending.get(&id).is_some_and(|v| !v.is_empty())
    }

    /// Forgets commits that texture `id` will never upload; their buffers stay
    /// pooled for its next commits.
    pub fn commit_discard(&mut self, id: u32) {
        self.commits.stats.take(id);

        if let Some(list) = self.commits.pending.remove(&id) {
            for pending in list {
                self.commits.recycle_for(id, pending.staging);
            }
        }
    }

    /// Commits of texture `id` waiting for the next frame, and the area they cover.
    /// Callers merge many into one before reserving more (SYS-03).
    pub fn commit_extent(&self, id: u32) -> (usize, Option<Area>) {
        let list = self.commits.pending.get(&id).map_or(&[][..], Vec::as_slice);
        let extent = list.iter().map(|pending| pending.area).reduce(|a, b| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            let right =
                (i64::from(a.x) + i64::from(a.width)).max(i64::from(b.x) + i64::from(b.width));
            let bottom =
                (i64::from(a.y) + i64::from(a.height)).max(i64::from(b.y) + i64::from(b.height));

            Area {
                x,
                y,
                width: (right - i64::from(x)) as u32,
                height: (bottom - i64::from(y)) as u32,
            }
        });

        (list.len(), extent)
    }
}
