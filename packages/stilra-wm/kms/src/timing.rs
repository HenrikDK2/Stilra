use stilra_sys_display::drm::FlipEvent;

const INITIAL_LEAD_NS: u64 = 4_000_000;
const MIN_LEAD_NS: u64 = 2_000_000;
const SHORT_LEAD_NS: u64 = 1_000_000;
const MARGIN_NS: u64 = 500_000;
const MISS_BUMP_NS: u64 = 1_000_000;
const DECAY_NS: u64 = 100_000;
const WINDOW: usize = 64;
const BURST: usize = 8;

/// The repaint-lead floor. Measured demand plus margin is about 1 ms, so the
/// 2 ms floor binds on every frame. Misses still widen the lead above it.
fn floor() -> u64 {
    // opt-switch: owner=lead since=2026-12-16
    if stilra_sys::opt!("kms-lead-floor-1ms") {
        stilra_sys::opt_active!("kms-lead-floor-1ms");
        SHORT_LEAD_NS
    } else {
        MIN_LEAD_NS
    }
}

/// Leave at least 30% of the period for new commits unless the floor wins.
fn cap(period: u64) -> u64 {
    (period / 10 * 7).max(floor())
}

/// Recent frame demand as an adaptive repaint lead. A sample is the time from the
/// repaint deadline to the frame being ready: timer wake delay, CPU compose and, for a
/// GPU frame, completion of the render fence. Software frames have no fence term.
struct Lead {
    samples: [u64; WINDOW],
    next: usize,
    peaks: [usize; 2],
    held: u64,
}

impl Lead {
    fn new() -> Self {
        Self {
            samples: [0; WINDOW],
            next: 0,
            peaks: [0, 1],
            held: INITIAL_LEAD_NS,
        }
    }

    /// Rises at once, decays by `DECAY_NS` per frame, or with `kms-lead-tail` by a
    /// quarter of the excess over the target (at least `DECAY_NS`).
    fn push(&mut self, demand: u64, period: u64) {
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
    fn late_flip(&mut self, period: u64) {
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

    fn target(&self, period: u64) -> u64 {
        // Only the largest sample can exceed the runner-up. Use that
        // isolated peak only while it is still in the short burst window.
        let [peak, repeated] = self.peaks;
        let age = (self.next + WINDOW - 1 - peak) % WINDOW;
        self.samples[if age < BURST { peak } else { repeated }]
            .saturating_add(MARGIN_NS)
            .clamp(floor(), cap(period))
    }

    fn get(&self, period: u64) -> u64 {
        self.held.clamp(floor(), cap(period))
    }
}

/// Fixed refresh grid anchored by the latest synchronized DRM completion.
#[derive(Default)]
pub struct Timing {
    anchor: Option<u64>,
    period: u64,
    lead: Option<Lead>,
    armed: Option<u64>,
    expected: Option<u64>,
    /// When the compositor's own work for the current frame was done, client
    /// waits excluded. `None` while unknown (no measurement, or a lost fence).
    ready: Option<u64>,
    /// When the repaint timer was serviced for `armed`.
    woke: u64,
    /// A GPU frame whose render fence has not been reported yet.
    gpu: Option<Composed>,
}

/// CPU side of a submitted GPU frame.
#[derive(Clone, Copy)]
struct Composed {
    deadline: u64,
    woke: u64,
    done: u64,
}

impl Timing {
    pub fn new(refresh_mhz: i32) -> Self {
        Self {
            anchor: None,
            period: 1_000_000_000_000 / refresh_mhz.max(1) as u64,
            lead: None,
            armed: None,
            expected: None,
            ready: None,
            woke: 0,
            gpu: None,
        }
    }

    pub fn lead(&self) -> u64 {
        self.lead
            .as_ref()
            .map_or(INITIAL_LEAD_NS, |lead| lead.get(self.period))
    }

    /// The repaint timer fired for `deadline`.
    pub fn wake(&mut self, deadline: u64) {
        self.armed = Some(deadline);
        self.expected = Some(self.next_vblank(deadline));
        self.ready = None;
    }

    /// The timer was serviced at `now`, after the deadline it was set for.
    pub fn woke(&mut self, now: u64) {
        self.woke = now;
    }

    /// A frame without a render fence was submitted; its demand is how far past the
    /// deadline it ran.
    pub fn frame_done(&mut self, now: u64) {
        if let Some(deadline) = self.armed.take() {
            self.demand(deadline, self.woke, now, now);
        }
    }

    /// A GPU frame was submitted; its demand is known once the render fence signals.
    pub fn compose_done(&mut self, now: u64) {
        if let Some(deadline) = self.armed.take() {
            self.gpu = Some(Composed {
                deadline,
                woke: self.woke,
                done: now,
            });
        }
    }

    /// The render fence of the submitted GPU frame signalled at `now`.
    pub fn gpu_done(&mut self, now: u64) {
        if let Some(frame) = self.gpu.take() {
            self.demand(frame.deadline, frame.woke, frame.done, now);
        }
    }

    /// As `gpu_done`, but the time the frame sat waiting for clients' unfinished
    /// writes (`client_wait`: when the last such fence signalled) is not demand:
    /// a slow game frame must not lengthen the lead of every later frame.
    pub fn gpu_done_after(&mut self, now: u64, client_wait: Option<u64>) {
        // opt-switch: owner=lead since=2026-12-16
        let wait = client_wait.filter(|_| stilra_sys::opt!("lead-excl-client-wait"));
        if wait.is_some() {
            stilra_sys::opt_active!("lead-excl-client-wait");
        }
        let Some(frame) = self.gpu.take() else {
            return;
        };
        let ready = match wait {
            Some(signal) => now - signal.clamp(frame.done, now).saturating_sub(frame.done),
            None => now,
        };
        self.demand(frame.deadline, frame.woke, frame.done, ready);
    }

    /// The repaint was a cursor-plane commit: nothing was composed to measure.
    pub fn cursor_only(&mut self) {
        self.armed = None;
        self.gpu = None;
        self.expected = None;
        self.ready = None;
    }

    /// Records one frame's demand, split into wake delay, compose and GPU time.
    fn demand(&mut self, deadline: u64, woke: u64, composed: u64, ready: u64) {
        let composed = composed.max(deadline);
        let woke = woke.clamp(deadline, composed);
        let ready = ready.max(composed);
        stilra_trace::profile::instant!(
            "frame-demand",
            [deadline, woke - deadline, composed - woke, ready - composed]
        );
        self.ready = Some(ready);
        self.sample(ready - deadline);
    }

    /// A flip landing a refresh late means the lead was too short, whatever we
    /// measured. With `kms-lead-tail` only a frame whose own compose or GPU time
    /// ran up to the vblank counts; a frame the compositor finished in time was
    /// held back by a client or a buffer that was not ready.
    pub fn flip_landed(&mut self, timestamp: u64) {
        // The fence report never arrived (it signals before the flip); keep the CPU
        // part. The GPU time is unknown, so the frame still counts as self-caused.
        let lost_fence = self.gpu.take().inspect(|frame| {
            self.demand(frame.deadline, frame.woke, frame.done, frame.done);
        });
        let ready = self.ready.take().filter(|_| lost_fence.is_none());

        if let Some(expected) = self.expected.take()
            && timestamp > expected + self.period / 2
        {
            // opt-switch: owner=lead since=2026-12-16
            let tail = stilra_sys::opt!("kms-lead-tail");
            if tail {
                stilra_sys::opt_active!("kms-lead-tail");
            }
            let own = !tail || ready.is_none_or(|ready| ready + MARGIN_NS > expected);
            if own {
                self.lead
                    .get_or_insert_with(Lead::new)
                    .late_flip(self.period);
            }
        }
    }

    fn sample(&mut self, demand: u64) {
        let period = self.period;
        self.lead.get_or_insert_with(Lead::new).push(demand, period);
    }

    pub fn observe(&mut self, timestamp: u64, variable: bool) {
        self.anchor = (!variable).then_some(timestamp);
    }

    pub fn observe_callback(&mut self, timestamp: u64) {
        if self.anchor.is_none_or(|anchor| timestamp > anchor) {
            self.observe(timestamp, false);
        }
    }

    pub fn observe_event(&mut self, event: &FlipEvent, variable: bool) {
        note_flip_event(event);

        if event.page_flip {
            self.flip_landed(timestamp(event));
        }

        self.observe(timestamp(event), variable);
    }

    /// Repaint ahead of the next vblank, or immediately inside its lead window.
    pub fn deadline(&self, now: u64) -> Option<u64> {
        self.deadline_with_lead(now, self.lead())
    }

    pub fn deadline_with_lead(&self, now: u64, lead_ns: u64) -> Option<u64> {
        let anchor = self.anchor?;
        if self.period == 0 {
            return None;
        }
        let elapsed = now.saturating_sub(anchor);
        let vblank = now.saturating_add(self.period - elapsed % self.period);
        let deadline = vblank.saturating_sub(lead_ns.min(cap(self.period)));

        (deadline > now).then_some(deadline)
    }

    pub fn next_vblank(&self, now: u64) -> u64 {
        if self.period == 0 {
            return now;
        }
        let anchor = self.anchor.unwrap_or(now);

        now.saturating_add(self.period - now.saturating_sub(anchor) % self.period)
    }

    pub fn predicted(&self) -> u64 {
        self.anchor
            .map_or(0, |_| self.next_vblank(stilra_sys::time::monotonic_ns()))
    }

    pub fn after_anchor(&self) -> Option<u64> {
        self.anchor.map(|anchor| anchor + self.period)
    }
}

pub fn timestamp(event: &FlipEvent) -> u64 {
    u64::from(event.seconds) * 1_000_000_000 + u64::from(event.microseconds) * 1000
}

pub fn note_flip_event(event: &FlipEvent) {
    if event.page_flip {
        stilra_trace::profile::instant!(
            "page-flip",
            [
                event.user_data,
                timestamp(event),
                u64::from(event.sequence),
                u64::from(event.crtc)
            ]
        );
    }
}

#[cfg(test)]
mod fake_display;
#[cfg(test)]
mod tests;
