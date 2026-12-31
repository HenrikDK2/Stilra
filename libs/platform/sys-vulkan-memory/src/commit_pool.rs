//! Staging buffers that carry commit copies, pooled between commits.
//!
//! Each texture keeps its largest finished buffer as a spare, so a surface that
//! commits a full image every time reuses one already-faulted buffer instead of
//! allocating, zeroing and faulting a new one per commit. The spare outlives idle
//! trims for `SPARE_NS` after its last use, then it is freed: a window that stopped
//! committing holds no image-sized staging. It also goes away with the texture
//! (`retain`) or `release`.
use super::Area;
use super::commit_stats::Ledger;
use super::staging::Staging;
use std::collections::HashMap;
use stilra_sys::time::monotonic_ns;

pub use super::staging::{BUFFER_USAGE_TRANSFER_SRC, chunk_capacity as bucket};
#[cfg(test)]
use super::staging::{LARGE_CHUNK_STEP as LARGE, MIN_CHUNK_SIZE as GRANULE};
/// Idle buffers kept for the next commits: at most this many, holding at most
/// `FREE_BYTES`. Older ones are freed first; `trim` frees the rest when idle.
const FREE_BUFFERS: usize = 8;
/// Empty record vectors retained between ordinary frames.
const MAX_RECORDS: usize = 64;
const FREE_BYTES: usize = 4 << 20;
/// Total spare capacity retained across all textures.
const SPARE_BYTES: usize = 8 << 20;
/// How long a texture's spare waits for the next commit. A burst of commits (typing,
/// scrolling, video) reuses it; after a pause the next commit allocates again.
pub const SPARE_NS: u64 = 3_000_000_000;
/// Reusable buffers serve requests down to this fraction of their size.
pub const SPARE_FIT: usize = 4;
pub struct Pending {
    pub area: Area,
    pub staging: Staging,
}

/// Staging buffers holding commits the next frame has not uploaded yet.
#[derive(Default)]
pub struct CommitCopies {
    pub pending: HashMap<u32, Vec<Pending>>,
    pub stats: Ledger,
    /// Recorded into the frame in flight, by texture.
    inflight: Vec<(u32, Staging)>,
    free: Vec<Staging>,
    lists: Vec<Vec<Pending>>,
    /// Largest finished buffer of each texture and when it was last put back.
    spare: HashMap<u32, (Staging, u64)>,
}

impl CommitCopies {
    pub fn list(&mut self, id: u32) -> &mut Vec<Pending> {
        self.pending
            .entry(id)
            .or_insert_with(|| self.lists.pop().unwrap_or_default())
    }

    pub fn keep_list(&mut self, list: Vec<Pending>) {
        debug_assert!(list.is_empty());
        if self.lists.len() < FREE_BUFFERS && list.capacity() <= MAX_RECORDS {
            self.lists.push(list);
        }
    }

    /// Keeps `staging` for reuse; the oldest idle buffers go first over budget.
    fn recycle(&mut self, staging: Staging) {
        self.free.push(staging);

        let mut bytes: usize = self.free.iter().map(Staging::len).sum();
        let mut excess = self.free.len().saturating_sub(FREE_BUFFERS);

        while excess > 0 || bytes > FREE_BYTES {
            let Some(oldest) = (!self.free.is_empty()).then(|| self.free.remove(0)) else {
                break;
            };

            bytes -= oldest.len();
            excess = excess.saturating_sub(1);
        }
    }

    /// Evicts oldest spares other than `keep_id` until total spare bytes fit `SPARE_BYTES`.
    fn trim_spare_budget(&mut self, keep_id: u32) {
        let mut total: usize = self.spare.values().map(|(staging, _)| staging.len()).sum();

        while total > SPARE_BYTES {
            let Some((&evict_id, (staging, _))) = self
                .spare
                .iter()
                .filter(|&(&id, _)| id != keep_id)
                .min_by_key(|(_, (_, at))| *at)
            else {
                break;
            };
            total -= staging.len();
            self.spare.remove(&evict_id);
        }
    }

    /// Keeps `staging` as texture `id`'s spare when it is the larger one and within budget.
    pub fn recycle_for(&mut self, id: u32, staging: Staging) {
        if staging.len() > SPARE_BYTES {
            return;
        }

        let now = monotonic_ns();

        match self.spare.remove(&id) {
            Some((old, used)) if old.len() >= staging.len() => {
                // The larger spare was not used: its retention keeps running.
                self.spare.insert(id, (old, used));
                self.recycle(staging);
            }
            old => {
                self.spare.insert(id, (staging, now));
                old.into_iter().for_each(|(old, _)| self.recycle(old));
                self.trim_spare_budget(id);
            }
        }
    }

    /// Idle buffer for texture `id` that fits `size`: its spare, else the free
    /// buffer with the least waste.
    pub fn take(&mut self, id: u32, size: usize) -> Option<Staging> {
        let limit = bucket(size).saturating_mul(SPARE_FIT);
        if let Some((spare, used)) = self.spare.remove(&id) {
            // A spare several times the request stays where it is: small commits must
            // not keep an image-sized buffer alive past its retention.
            if spare.len() >= size && spare.len() <= limit {
                return Some(spare);
            }

            if spare.len() >= size {
                self.spare.insert(id, (spare, used));
            } else {
                self.recycle(spare);
            }
        }

        let index = self
            .free
            .iter()
            .enumerate()
            // A generic buffer becomes this texture's spare after completion;
            // apply the same fit bound before giving it a new retention window.
            .filter(|(_, staging)| staging.len() >= size && staging.len() <= limit)
            .min_by_key(|(_, staging)| staging.len())
            .map(|(index, _)| index)?;

        Some(self.free.remove(index))
    }

    /// Drops the commits and spares of textures `keep` rejects.
    pub fn retain(&mut self, keep: impl Fn(u32) -> bool) {
        let gone: Vec<u32> = self
            .pending
            .keys()
            .copied()
            .filter(|id| !keep(*id))
            .collect();

        for id in gone {
            for pending in self.pending.remove(&id).unwrap_or_default() {
                self.recycle(pending.staging);
            }
        }

        self.spare.retain(|id, _| keep(*id));
    }

    /// Frees texture `id`'s spare: its commits stop going through staging.
    pub fn release(&mut self, id: u32) {
        self.spare.remove(&id);
    }

    fn needs_short_trim(&self) -> bool {
        !self.free.is_empty() || !self.inflight.is_empty()
    }

    /// Buffers no commit is waiting on.
    pub fn holds_idle(&self) -> bool {
        self.needs_short_trim() || !self.spare.is_empty()
    }

    /// With only spares left, no trim can free anything before the first expiry.
    pub fn idle_deadline(&self, short: u64) -> Option<u64> {
        if self.needs_short_trim() {
            return Some(short);
        }

        self.spare.values().map(|(_, at)| at + SPARE_NS).min()
    }

    /// Keeps `staging`, which the recording frame copies from, until `complete`.
    #[inline]
    pub fn hold_inflight(&mut self, id: u32, staging: Staging) {
        self.inflight.push((id, staging));
    }

    /// Frees idle buffers, and spares unused for `SPARE_NS`. Returns how long the
    /// youngest remaining spare still has.
    ///
    /// # Safety
    ///
    /// No pending command may use a pooled buffer.
    pub unsafe fn trim(&mut self, now: u64) -> Option<u64> {
        self.free.clear();
        self.lists.clear();
        if self.inflight.is_empty() {
            self.inflight = Vec::new();
        }
        self.expire_spares(now);

        let left = |(_, at): &(Staging, u64)| SPARE_NS - now.saturating_sub(*at);

        self.spare.values().map(left).max()
    }

    fn expire_spares(&mut self, now: u64) {
        self.spare
            .retain(|_, (_, at)| now.saturating_sub(*at) < SPARE_NS);
    }

    /// Returns the in-flight buffers to the pool.
    ///
    /// # Safety
    ///
    /// The frame that recorded the in-flight copies must have completed.
    ///
    /// ```compile_fail,E0133
    /// fn probe(commits: &mut stilra_sys_vulkan_memory::commit_pool::CommitCopies) {
    ///     commits.complete();
    /// }
    /// ```
    pub unsafe fn complete(&mut self) {
        let mut completed = std::mem::take(&mut self.inflight);
        for (id, staging) in completed.drain(..) {
            self.recycle_for(id, staging);
        }
        if completed.capacity() <= MAX_RECORDS {
            self.inflight = completed;
        }

        // While frames flow no idle trim runs: a window that went quiet still lets go.
        if !self.spare.is_empty() {
            self.expire_spares(monotonic_ns());
        }
    }

    pub fn bytes(&self) -> usize {
        self.memory().iter().sum()
    }

    /// Buffer capacities, split without completing copies or expiring spares.
    pub fn memory(&self) -> [usize; 4] {
        [
            self.pending
                .values()
                .flatten()
                .map(|p| p.staging.len())
                .sum(),
            self.inflight.iter().map(|(_, staging)| staging.len()).sum(),
            self.free.iter().map(Staging::len).sum(),
            self.spare.values().map(|(staging, _)| staging.len()).sum(),
        ]
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;
    use std::rc::Rc;

    #[test]
    fn free_fits_reuse_the_smallest_buffer_and_preserve_oversized_spare_expiry() {
        let Ok(device) = crate::Device::open(0) else {
            eprintln!("skipped: no Vulkan device");
            return;
        };

        let graphics = Rc::new(crate::QuadPipelines::new(Rc::new(device)).unwrap());
        let mut copies = CommitCopies::default();
        for size in [8, 4, 1, 2].map(|size| size * GRANULE) {
            copies
                .recycle(Staging::new(graphics.clone(), size, BUFFER_USAGE_TRANSFER_SRC).unwrap());
        }
        let small = copies.take(7, GRANULE - 1).unwrap();
        assert_eq!(small.len(), GRANULE);
        let handle = small.buffer();
        copies.recycle_for(7, small);
        for _ in 0..8 {
            let reused = copies.take(7, GRANULE - 1).unwrap();
            assert_eq!(reused.buffer(), handle);
            copies.recycle_for(7, reused);
        }
        copies.release(7);
        for expected in [2, 4].map(|size| size * GRANULE) {
            assert_eq!(copies.take(8, GRANULE - 1).unwrap().len(), expected);
        }
        assert!(copies.take(8, GRANULE - 1).is_none());
        assert_eq!(copies.memory()[2], 8 * GRANULE);
        let large = copies.take(8, 8 * GRANULE).unwrap();
        copies.recycle_for(8, large);
        let at = copies.spare[&8].1;
        assert!(copies.take(8, GRANULE - 1).is_none());
        assert_eq!(copies.spare[&8].1, at);
        copies.expire_spares(at + SPARE_NS - 1);
        assert_eq!(copies.memory()[3], 8 * GRANULE);
        copies.expire_spares(at + SPARE_NS);
        assert_eq!(copies.bytes(), 0);
    }

    #[test]
    fn free_and_spare_budgets_evict_oversized_buffers() {
        let Ok(device) = crate::Device::open(0) else {
            eprintln!("skipped: no Vulkan device");
            return;
        };

        let graphics = Rc::new(crate::QuadPipelines::new(Rc::new(device)).unwrap());
        let mut copies = CommitCopies::default();

        // Buffers over SPARE_BYTES are dropped instead of pinned as spares.
        let oversized = Staging::new(
            graphics.clone(),
            SPARE_BYTES + LARGE,
            BUFFER_USAGE_TRANSFER_SRC,
        )
        .unwrap();
        copies.recycle_for(1, oversized);
        assert_eq!(copies.memory()[3], 0);

        // Two 6 MiB spares exceed SPARE_BYTES (8 MiB): the older one is evicted.
        for id in [2u32, 3u32] {
            let buffer =
                Staging::new(graphics.clone(), 6 << 20, BUFFER_USAGE_TRANSFER_SRC).unwrap();
            copies.recycle_for(id, buffer);
        }
        assert!(copies.memory()[3] <= SPARE_BYTES);
        assert_eq!(copies.memory()[3], 6 << 20);

        // Free list is capped at FREE_BYTES (4 MiB).
        for _ in 0..3 {
            let buffer =
                Staging::new(graphics.clone(), 2 << 20, BUFFER_USAGE_TRANSFER_SRC).unwrap();
            copies.recycle(buffer);
        }
        assert!(copies.memory()[2] <= FREE_BYTES);
        assert_eq!(copies.memory()[2], 4 << 20);
    }

    #[test]
    fn budget_caps_are_tightened() {
        assert_eq!(FREE_BYTES, 4 << 20);
        assert_eq!(SPARE_BYTES, 8 << 20);
        assert_eq!(SPARE_FIT, 4);
    }
}

#[cfg(test)]
mod storage_tests;
