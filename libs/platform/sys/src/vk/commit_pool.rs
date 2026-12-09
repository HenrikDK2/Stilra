//! Staging buffers that carry commit copies, pooled between commits.
//!
//! Each texture keeps its largest finished buffer as a spare, so a surface that
//! commits a full image every time reuses one already-faulted buffer instead of
//! allocating, zeroing and faulting a new one per commit. The spare outlives idle
//! trims and goes away with the texture (`retain`) or `release`.
use super::canvas::Area;
use super::commit_stats::Ledger;
use super::staging::Staging;
use std::collections::HashMap;

/// Smallest staging buffer; sizes round up to a power of two up to `LARGE`.
const GRANULE: usize = 64 * 1024;
/// Above this, sizes round up to a multiple of it instead of a power of two.
const LARGE: usize = 1 << 20;
/// Idle buffers kept for the next commits: at most this many, holding at most
/// `FREE_BYTES`. Older ones are freed first; `trim` frees the rest when idle.
const FREE_BUFFERS: usize = 8;
const FREE_BYTES: usize = 16 << 20;
/// `VK_BUFFER_USAGE_TRANSFER_SRC_BIT`.
pub(super) const BUFFER_USAGE_TRANSFER_SRC: u32 = 0x1;

/// Capacity of the buffer that serves `size` bytes, so buffers serve damage of
/// slightly different sizes.
pub(super) fn bucket(size: usize) -> usize {
    if size > LARGE {
        size.next_multiple_of(LARGE)
    } else {
        size.next_power_of_two().max(GRANULE)
    }
}

pub(super) struct Pending {
    pub(super) area: Area,
    pub(super) staging: Staging,
}

/// Staging buffers holding commits the next frame has not uploaded yet.
#[derive(Default)]
pub(super) struct CommitCopies {
    pub(super) pending: HashMap<u32, Vec<Pending>>,
    pub(super) stats: Ledger,
    /// Recorded into the frame in flight, by texture.
    pub(super) inflight: Vec<(u32, Staging)>,
    free: Vec<Staging>,
    /// Largest finished buffer of each texture, kept across idle trims.
    spare: HashMap<u32, Staging>,
}

impl CommitCopies {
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

    /// Keeps `staging` as texture `id`'s spare when it is the larger one.
    pub(super) fn recycle_for(&mut self, id: u32, staging: Staging) {
        match self.spare.remove(&id) {
            Some(old) if old.len() >= staging.len() => {
                self.spare.insert(id, old);
                self.recycle(staging);
            }
            old => {
                self.spare.insert(id, staging);
                old.into_iter().for_each(|old| self.recycle(old));
            }
        }
    }

    /// Idle buffer for texture `id` that fits `size`: its spare, else the free
    /// buffer with the least waste.
    pub(super) fn take(&mut self, id: u32, size: usize) -> Option<Staging> {
        if let Some(spare) = self.spare.remove(&id) {
            if spare.len() >= size {
                return Some(spare);
            }

            self.recycle(spare);
        }

        let index = self
            .free
            .iter()
            .enumerate()
            .filter(|(_, staging)| staging.len() >= size)
            .min_by_key(|(_, staging)| staging.len())
            .map(|(index, _)| index)?;

        Some(self.free.remove(index))
    }

    /// Drops the commits and spares of textures `keep` rejects.
    pub(super) fn retain(&mut self, keep: impl Fn(u32) -> bool) {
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
    pub(super) fn release(&mut self, id: u32) {
        self.spare.remove(&id);
    }

    /// Buffers no commit is waiting on.
    pub(super) fn holds_idle(&self) -> bool {
        !self.free.is_empty() || !self.inflight.is_empty()
    }

    /// Frees idle buffers once no frame is using them; spares stay.
    pub(super) fn trim(&mut self) {
        self.free.clear();
    }

    /// The frame that recorded the in-flight copies completed.
    pub(super) fn complete(&mut self) {
        for (id, staging) in std::mem::take(&mut self.inflight) {
            self.recycle_for(id, staging);
        }
    }

    pub(super) fn bytes(&self) -> usize {
        let pending = self.pending.values().flatten().map(|p| p.staging.len());

        pending
            .chain(self.inflight.iter().map(|(_, staging)| staging.len()))
            .chain(self.free.iter().map(Staging::len))
            .chain(self.spare.values().map(Staging::len))
            .sum()
    }
}
