//! One bounded rolling lane of samples.
use super::Sample;
pub(in crate::profile::recorder) use store::Store;

#[path = "store.rs"]
pub(in crate::profile::recorder) mod store;

/// Above this many bytes a lane grows by this much at a time instead of doubling, so the
/// resident size tracks use rather than jumping to twice what was needed.
const CHUNK_BYTES: usize = 16 * 1024 * 1024;

pub(super) struct Lane {
    pub(super) samples: Store,
    /// Slots the lane may grow to; storage is acquired as events arrive.
    pub(super) cap: usize,
    pub(super) overwritten: usize,
    pub(super) next: usize,
    /// Hand a full block to the session writer instead of overwriting the oldest samples.
    pub(super) seal: bool,
}

impl Lane {
    pub(super) fn new(capacity: usize) -> Self {
        Self {
            samples: Store::default(),
            cap: capacity,
            overwritten: 0,
            next: 0,
            seal: false,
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
        if self.samples.len() < self.cap {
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
            self.samples[self.next] = sample;
            self.next = (self.next + 1) % self.samples.len();
            self.overwritten = self.overwritten.saturating_add(1);
        }
    }

    pub(super) fn clear(&mut self) {
        // Release storage so a new recording grows with its own use.
        self.samples = Store::default();
        self.next = 0;
        self.overwritten = 0;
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
}
