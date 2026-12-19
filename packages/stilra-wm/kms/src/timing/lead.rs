//! Adaptive repaint lead window and GPU contention baseline filter.

pub(super) const INITIAL_LEAD_NS: u64 = 4_000_000;
pub(super) const MIN_LEAD_NS: u64 = 2_000_000;
pub(super) const SHORT_LEAD_NS: u64 = 1_000_000;
pub(super) const MARGIN_NS: u64 = 500_000;
pub(super) const MISS_BUMP_NS: u64 = 1_000_000;
pub(super) const DECAY_NS: u64 = 100_000;
pub(super) const WINDOW: usize = 64;
pub(super) const BURST: usize = 8;

/// Rolling window for estimating steady-state compositor GPU execution time.
const GPU_WINDOW: usize = 7;
/// Minimum GPU samples before filtering transient GFX-ring contention spikes.
const GPU_MIN_SAMPLES: usize = 4;
/// Multiplier and additive slack above the rolling median that defines a transient
/// GFX-ring contention spike rather than normal compositor variance.
const CONTENTION_FACTOR: u64 = 3;
const CONTENTION_SLACK_NS: u64 = 1_000_000;

/// The repaint-lead floor. Measured demand plus margin is about 1 ms, so the
/// 2 ms floor binds on every frame. Misses still widen the lead above it.
pub(super) fn floor() -> u64 {
    // opt-switch: owner=lead since=2026-12-16
    if stilra_sys::opt!("kms-lead-floor-1ms") {
        stilra_sys::opt_active!("kms-lead-floor-1ms");
        SHORT_LEAD_NS
    } else {
        MIN_LEAD_NS
    }
}

/// Leave at least 30% of the period for new commits unless the floor wins.
pub(super) fn cap(period: u64) -> u64 {
    (period / 10 * 7).max(floor())
}

/// Recent frame demand as an adaptive repaint lead. A sample is the time from the
/// repaint deadline to the frame being ready: timer wake delay, CPU compose and, for a
/// GPU frame, completion of the render fence. Software frames have no fence term.
pub(super) struct Lead {
    samples: [u64; WINDOW],
    next: usize,
    peaks: [usize; 2],
    held: u64,
}

impl Lead {
    pub(super) fn new() -> Self {
        Self {
            samples: [0; WINDOW],
            next: 0,
            peaks: [0, 1],
            held: INITIAL_LEAD_NS,
        }
    }

    /// Rises at once, decays by `DECAY_NS` per frame, or with `kms-lead-tail` by a
    /// quarter of the excess over the target (at least `DECAY_NS`).
    pub(super) fn push(&mut self, demand: u64, period: u64) {
        self.replace(self.next, demand);
        self.next = (self.next + 1) % WINDOW;
        let target = self.target(period);
        let mut step = DECAY_NS;
        // opt-switch: owner=lead since=2026-12-16
        if stilra_sys::opt!("kms-lead-tail") {
            stilra_sys::opt_active!("kms-lead-tail");
            step = step.max(self.held.saturating_sub(target) / 4);
        }
        self.held = target.max(self.held.saturating_sub(step));
    }

    /// A late flip and its measured demand describe one frame. Counting both
    /// would turn an isolated stall into evidence of repeated slow frames.
    pub(super) fn late_flip(&mut self, period: u64) {
        let last = (self.next + WINDOW - 1) % WINDOW;
        let bumped = self.get(period).saturating_add(MISS_BUMP_NS);
        self.replace(last, self.samples[last].max(bumped));
        self.held = bumped.saturating_add(MARGIN_NS).min(cap(period));
    }

    /// Only losing one of the two largest samples can expose an unknown peak.
    fn replace(&mut self, slot: usize, demand: u64) {
        let [first, second] = self.peaks;
        let threshold = self.samples[second];
        self.samples[slot] = demand;
        if demand >= threshold {
            self.peaks = [if slot == first { second } else { first }, slot];
        } else if slot == first || slot == second {
            let other = if slot == first { second } else { first };
            let mut runner = slot;
            for i in 0..WINDOW {
                if i != other && self.samples[i] > self.samples[runner] {
                    runner = i;
                }
            }
            self.peaks = [other, runner];
        } else {
            return;
        }

        if self.samples[self.peaks[1]] >= self.samples[self.peaks[0]] {
            self.peaks.swap(0, 1);
        }
    }

    pub(super) fn target(&self, period: u64) -> u64 {
        // Only the largest sample can exceed the runner-up. Use that
        // isolated peak only while it is still in the short burst window.
        let [peak, repeated] = self.peaks;
        let age = (self.next + WINDOW - 1 - peak) % WINDOW;
        self.samples[if age < BURST { peak } else { repeated }]
            .saturating_add(MARGIN_NS)
            .clamp(floor(), cap(period))
    }

    pub(super) fn get(&self, period: u64) -> u64 {
        self.held.clamp(floor(), cap(period))
    }
}

/// Rolling median of recent compositor GPU completion times.
///
/// Transient GFX-ring contention spikes behind heavy 3D games stand far above the
/// compositor's steady-state GPU work; substituting the baseline prevents two
/// sporadic spikes from pinning `repaint_lead_ns` to `cap(period)` (70% of refresh),
/// while genuine sustained GPU load shifts the median within 4 frames.
#[derive(Default)]
pub(super) struct GpuBaseline {
    recent: [u64; GPU_WINDOW],
    next: usize,
    len: usize,
}

impl GpuBaseline {
    pub(super) fn record(&mut self, gpu_ns: u64) {
        self.recent[self.next] = gpu_ns;
        self.next = (self.next + 1) % GPU_WINDOW;
        self.len = (self.len + 1).min(GPU_WINDOW);
    }

    fn median(&self) -> u64 {
        let mut sorted = [0; GPU_WINDOW];
        sorted[..self.len].copy_from_slice(&self.recent[..self.len]);
        sorted[..self.len].sort_unstable();
        sorted[self.len / 2]
    }

    /// Records `gpu_ns` and returns `(effective_gpu_ns, contended)`.
    pub(super) fn filter(&mut self, gpu_ns: u64) -> (u64, bool) {
        self.record(gpu_ns);
        if self.len < GPU_MIN_SAMPLES {
            return (gpu_ns, false);
        }
        let baseline = self.median();
        let ceiling = baseline
            .saturating_mul(CONTENTION_FACTOR)
            .saturating_add(CONTENTION_SLACK_NS);
        if gpu_ns > ceiling {
            (baseline, true)
        } else {
            (gpu_ns, false)
        }
    }
}
