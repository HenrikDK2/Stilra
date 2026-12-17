//! One bounded rolling lane of samples.
use super::Sample;
use std::sync::Arc;
pub(in crate::profile::recorder) use store::{Frozen, Store};

#[path = "store.rs"]
pub(in crate::profile::recorder) mod store;

/// Above this many bytes a lane grows by this much at a time instead of doubling, so the
/// resident size tracks use rather than jumping to twice what was needed.
const CHUNK_BYTES: usize = 16 * 1024 * 1024;

/// A lane keeps at most this many frozen chunks; a dump past it copies the live store instead.
const MAX_FROZEN: usize = 32;

pub(super) struct Lane {
    pub(super) samples: Store,
    /// Slots the lane may grow to; storage is acquired as events arrive.
    pub(super) cap: usize,
    pub(super) overwritten: usize,
    pub(super) next: usize,
    /// Hand a full block to the session writer instead of overwriting the oldest samples.
    pub(super) seal: bool,
    /// Earlier dumps' events, shared with them instead of copied; oldest first.
    pub(super) frozen: Vec<Arc<Frozen>>,
    /// Events in `frozen`; they count against `cap` with the live store.
    held: usize,
}

impl Lane {
    pub(super) fn new(capacity: usize) -> Self {
        Self {
            samples: Store::default(),
            cap: capacity,
            overwritten: 0,
            next: 0,
            seal: false,
            frozen: Vec::new(),
            held: 0,
        }
    }

    /// A lane that drains to the session writer when full, if `seal`.
    pub(super) fn sealing(capacity: usize, seal: bool) -> Self {
        Self {
            seal,
            ..Self::new(capacity)
        }
    }

    pub(super) fn push(&mut self, sample: Sample) {
        let total = self.len();
        // Frozen events go only once what is left still fills the budget, so a rolling dump
        // keeps the window a wrapped ring would; the lane may hold up to one chunk more.
        let evict = total >= self.cap
            && self
                .frozen
                .first()
                .is_some_and(|oldest| total - oldest.len() >= self.cap);

        if evict {
            let len = self.frozen.remove(0).len();
            self.held -= len;
            self.overwritten = self.overwritten.saturating_add(len);
            self.push(sample);
        } else if self.samples.len() < self.cap && (total < self.cap || !self.frozen.is_empty()) {
            // opt-switch: owner=lead since=2026-12-16
            if stilra_sys::opt!("profile-lane-mmap") && self.samples.push_mapped(sample, self.cap) {
                stilra_sys::opt_active!("profile-lane-mmap");
                return;
            }

            let heap = self.samples.heap_mut();
            if heap.len() == heap.capacity() {
                let chunk = CHUNK_BYTES / size_of::<Sample>();
                let current = heap.capacity();

                let grown = if current < chunk {
                    current * 2
                } else {
                    current + chunk
                };
                // `clamp(256, cap)` panics for a lane smaller than 256 slots.
                let target = grown.max(256).min(self.cap);
                heap.reserve_exact(target - heap.len());
            }

            heap.push(sample);
        } else if self.seal {
            super::session::submit(self.samples.take_vec());
            // opt-switch: owner=lead since=2026-12-16
            if !(stilra_sys::opt!("profile-lane-mmap")
                && self.samples.push_mapped(sample, self.cap))
            {
                self.samples.heap_mut().push(sample);
            } else {
                stilra_sys::opt_active!("profile-lane-mmap");
            }
        } else {
            self.samples.set(self.next, sample);
            self.next = (self.next + 1) % self.samples.len();
            self.overwritten = self.overwritten.saturating_add(1);
        }
    }

    pub(super) fn clear(&mut self) {
        // Release storage so a new recording grows with its own use.
        self.samples = Store::default();
        self.frozen.clear();
        self.held = 0;
        self.next = 0;
        self.overwritten = 0;
    }

    /// Hand the live events to a dump without copying them: they move into a shared chunk and
    /// the lane continues in a fresh store. `false` (nothing moved) once too many chunks pile up.
    pub(super) fn freeze(&mut self) -> bool {
        if self.samples.len() == 0 {
            return true;
        }

        // A sealing lane hands full blocks to the session writer; frozen ones would never reach it.
        if self.seal || self.frozen.len() >= MAX_FROZEN {
            return false;
        }

        let store = std::mem::take(&mut self.samples);
        self.held += store.len();
        self.frozen.push(Arc::new(Frozen::new(store)));
        self.next = 0;
        true
    }

    /// Move every frozen event onto `out` and forget the chunks (the lane is being consumed).
    pub(super) fn drain_frozen(&mut self, out: &mut Vec<Sample>) {
        for chunk in self.frozen.drain(..) {
            chunk.append_where(out, |_| true);
        }
        self.held = 0;
    }

    /// Bytes backing the lane, frozen chunks included.
    pub(super) fn resident_bytes(&self) -> usize {
        self.samples.resident_bytes()
            + self
                .frozen
                .iter()
                .map(|chunk| chunk.resident_bytes())
                .sum::<usize>()
    }

    /// Bytes holding events, frozen chunks included.
    pub(super) fn occupied_bytes(&self) -> usize {
        self.samples.len() * self.samples.slot_bytes()
            + self
                .frozen
                .iter()
                .map(|chunk| chunk.occupied_bytes())
                .sum::<usize>()
    }

    /// Events held by the lane, frozen or live.
    pub(super) fn len(&self) -> usize {
        self.held + self.samples.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lane_smaller_than_the_first_growth_step_wraps_without_panic() {
        let mut lane = Lane::new(40);
        let sample = Sample {
            name: "x",
            timestamp_ns: 0,
            duration_ns: None,
            args: [0; 4],
            thread: 0,
            counter: false,
        };

        for _ in 0..100 {
            lane.push(sample);
        }

        assert_eq!((lane.samples.len(), lane.overwritten), (40, 60));
    }

    #[test]
    fn frozen_chunks_count_against_the_cap_and_roll_oldest_first() {
        let mut lane = Lane::new(6);
        let at = |n: u64| Sample {
            name: "x",
            timestamp_ns: n,
            duration_ns: None,
            args: [0; 4],
            thread: 0,
            counter: false,
        };
        (0..4).for_each(|n| lane.push(at(n)));
        assert!(lane.freeze());
        (4..8).for_each(|n| lane.push(at(n)));
        (8..10).for_each(|n| lane.push(at(n)));
        assert_eq!((lane.len(), lane.overwritten), (10, 0));
        lane.push(at(10));
        assert_eq!((lane.len(), lane.overwritten), (6, 5));
        let mut out = Vec::new();
        lane.frozen
            .iter()
            .for_each(|chunk| chunk.append_where(&mut out, |_| true));
        lane.samples.append_where(&mut out, |_| true);
        let mut times = out.iter().map(|s| s.timestamp_ns).collect::<Vec<_>>();
        times.sort_unstable();
        assert_eq!(times, [5, 6, 7, 8, 9, 10]);
    }
}
