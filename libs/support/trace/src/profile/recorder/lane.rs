//! One bounded rolling lane of samples.
use super::Sample;

/// Above this many bytes a lane grows by this much at a time instead of doubling, so the
/// resident size tracks use rather than jumping to twice what was needed.
const CHUNK_BYTES: usize = 16 * 1024 * 1024;

pub(super) struct Lane {
    pub(super) samples: Vec<Sample>,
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
            samples: Vec::new(),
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
            if self.samples.len() == self.samples.capacity() {
                let chunk = CHUNK_BYTES / size_of::<Sample>();
                let current = self.samples.capacity();

                let grown = if current < chunk {
                    current * 2
                } else {
                    current + chunk
                };
                // `clamp(256, cap)` panics for a lane smaller than 256 slots.
                let target = grown.max(256).min(self.cap);
                self.samples.reserve_exact(target - self.samples.len());
            }

            self.samples.push(sample);
        } else if self.seal {
            super::session::submit(std::mem::take(&mut self.samples));
            self.samples.push(sample);
        } else {
            self.samples[self.next] = sample;
            self.next = (self.next + 1) % self.samples.len();
            self.overwritten = self.overwritten.saturating_add(1);
        }
    }

    pub(super) fn clear(&mut self) {
        // Release storage so a new recording grows with its own use.
        self.samples = Vec::new();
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
