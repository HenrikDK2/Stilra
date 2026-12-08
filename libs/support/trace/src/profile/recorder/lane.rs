//! One bounded rolling lane of samples.
use super::Sample;

pub(super) struct Lane {
    pub(super) samples: Vec<Sample>,
    /// Slots the lane may grow to; storage is acquired as events arrive.
    pub(super) cap: usize,
    pub(super) overwritten: usize,
    pub(super) next: usize,
}

impl Lane {
    pub(super) fn new(capacity: usize) -> Self {
        Self {
            samples: Vec::new(),
            cap: capacity,
            overwritten: 0,
            next: 0,
        }
    }

    pub(super) fn push(&mut self, sample: Sample) {
        if self.samples.len() < self.cap {
            if self.samples.len() == self.samples.capacity() {
                // Grow geometrically (an `mremap` for large lanes) but never past the cap.
                let target = (self.samples.capacity() * 2).clamp(256, self.cap);
                self.samples.reserve_exact(target - self.samples.len());
            }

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
