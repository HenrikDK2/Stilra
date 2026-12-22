mod lead;

use lead::*;
use stilra_sys_display::drm::FlipEvent;

/// Refresh pacing anchored by the latest synchronized DRM completion (fixed grid or VRR).
#[derive(Default)]
pub struct Timing {
    anchor: Option<u64>,
    last_flip: Option<u64>,
    variable: bool,
    period: u64,
    /// How long before the timestamp of a flip the display took its frame, on a fixed grid.
    /// It takes one when the blanking starts; the kernel's timestamp is where that ends.
    blank: u64,
    lead: Option<Lead>,
    gpu_baseline: GpuBaseline,
    armed: Option<u64>,
    expected: Option<u64>,
    /// When the compositor's own work for the current frame was done, client
    /// waits excluded. `None` while unknown (no measurement, or a lost fence).
    ready: Option<u64>,
    /// True when the current frame's GPU fence suffered non-compositor GFX-ring contention.
    contended: bool,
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
            last_flip: None,
            variable: false,
            period: 1_000_000_000_000 / refresh_mhz.max(1) as u64,
            blank: 0,
            lead: None,
            gpu_baseline: GpuBaseline::default(),
            armed: None,
            expected: None,
            ready: None,
            contended: false,
            woke: 0,
            gpu: None,
        }
    }

    /// Sets the blanking from the lines a mode shows and scans. Counts that make no sense
    /// give none. Interlaced and repeated lines change both alike.
    pub fn blanking(mut self, visible: u16, total: u16) -> Self {
        self.blank = if visible == 0 || visible >= total {
            0
        } else {
            self.period * u64::from(total - visible) / u64::from(total)
        };
        self
    }

    /// The next time after `now` that the display takes a frame, on a fixed grid. `anchor`
    /// may lie ahead of `now` by up to the blanking.
    fn next_latch(&self, now: u64, anchor: u64) -> u64 {
        let taken = anchor.saturating_sub(self.blank);
        let now = now.max(taken);

        now.saturating_add(self.period - (now - taken) % self.period)
    }

    pub fn lead(&self) -> u64 {
        self.lead
            .as_ref()
            .map_or(INITIAL_LEAD_NS, |lead| lead.get(self.period))
    }

    /// The repaint timer fired for `deadline`.
    pub fn wake(&mut self, deadline: u64) {
        self.armed = Some(deadline);
        self.expected = Some(match self.anchor {
            Some(anchor) if self.period != 0 => {
                self.next_latch(deadline, anchor).saturating_add(self.blank)
            }
            _ => self.next_vblank(deadline),
        });
        self.ready = None;
        self.contended = false;
    }

    /// The timer was serviced at `now`, after the deadline it was set for.
    pub fn woke(&mut self, now: u64) {
        self.woke = now;
    }

    /// A frame without a render fence was submitted; its demand is how far past the
    /// deadline it ran.
    pub fn frame_done(&mut self, now: u64) {
        if let Some(deadline) = self.armed.take() {
            self.contended = false;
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
        self.gpu_done_measured(now, None, None);
    }

    /// As `gpu_done`, but the time the frame sat waiting for clients' unfinished
    /// writes (`client_wait`: when the last such fence signalled) is not demand:
    /// a slow game frame must not lengthen the lead of every later frame.
    pub fn gpu_done_after(&mut self, now: u64, client_wait: Option<u64>) {
        self.gpu_done_measured(now, client_wait, None);
    }

    /// As `gpu_done_after`, additionally excluding non-compositor GFX-ring queue wait
    /// either via an explicit on-GPU duration (`gpu_duration_ns`) or via the rolling
    /// compositor GPU baseline when transient contention spikes occur.
    pub fn gpu_done_measured(
        &mut self,
        now: u64,
        client_wait: Option<u64>,
        gpu_duration_ns: Option<u64>,
    ) {
        // opt-switch: owner=lead since=2026-12-16
        let wait = client_wait.filter(|_| stilra_sys::opt!("lead-excl-client-wait"));
        if wait.is_some() {
            stilra_sys::opt_active!("lead-excl-client-wait");
        }
        let Some(frame) = self.gpu.take() else {
            return;
        };
        let end = now.max(frame.done);
        let after_client = match wait {
            Some(signal) => end - signal.clamp(frame.done, end).saturating_sub(frame.done),
            None => end,
        };
        let gpu_ns = after_client.saturating_sub(frame.done);
        let (effective_gpu_ns, contended) = match gpu_duration_ns {
            Some(exec_ns) => {
                let effective = exec_ns.min(gpu_ns);
                self.gpu_baseline.record(effective);
                (effective, gpu_ns.saturating_sub(effective) > MARGIN_NS)
            }
            None => self.gpu_baseline.filter(gpu_ns),
        };
        self.contended = contended;
        let ready = frame.done.saturating_add(effective_gpu_ns);
        self.demand(frame.deadline, frame.woke, frame.done, ready);
    }

    /// The repaint was a cursor-plane commit: nothing was composed to measure.
    pub fn cursor_only(&mut self) {
        self.armed = None;
        self.gpu = None;
        self.expected = None;
        self.ready = None;
        self.contended = false;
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
    /// ran up to the blanking counts; a frame the compositor finished in time was
    /// held back by a client, GFX-ring contention or a buffer that was not ready.
    pub fn flip_landed(&mut self, timestamp: u64) {
        // The fence report never arrived (it signals before the flip); keep the CPU
        // part. The GPU time is unknown, so the frame still counts as self-caused.
        let lost_fence = self.gpu.take().inspect(|frame| {
            self.contended = false;
            self.demand(frame.deadline, frame.woke, frame.done, frame.done);
        });
        let ready = self.ready.take().filter(|_| lost_fence.is_none());
        let contended = std::mem::take(&mut self.contended);

        if let Some(expected) = self.expected.take()
            && timestamp > expected.saturating_add(self.period / 2)
        {
            // opt-switch: owner=lead since=2026-12-16
            let tail = stilra_sys::opt!("kms-lead-tail");
            if tail {
                stilra_sys::opt_active!("kms-lead-tail");
            }
            let latch = expected.saturating_sub(if self.variable { 0 } else { self.blank });
            let own = !tail
                || ready.is_none_or(|ready| {
                    if contended {
                        ready > latch
                    } else {
                        ready.saturating_add(MARGIN_NS) > latch
                    }
                });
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
        self.last_flip = Some(timestamp);
        self.variable = variable;
    }

    /// Clears pacing anchors after an asynchronous (tearing) flip that is not
    /// bound to vblank or VRR minimum-period pacing.
    pub fn clear_anchor(&mut self) {
        self.anchor = None;
        self.last_flip = None;
        self.variable = false;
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

    /// Repaint ahead of the next blanking (or VRR earliest flip), or immediately inside
    /// its lead window or once past the VRR minimum period.
    pub fn deadline(&self, now: u64) -> Option<u64> {
        self.deadline_with_lead(now, self.lead())
    }

    pub fn deadline_with_lead(&self, now: u64, lead_ns: u64) -> Option<u64> {
        if self.variable {
            return self.vrr_deadline_with_lead(now, None, lead_ns);
        }
        let anchor = self.anchor?;
        if self.period == 0 {
            return None;
        }
        let latch = self.next_latch(now, anchor);
        let deadline = latch.saturating_sub(lead_ns.min(cap(self.period)));

        (deadline > now).then_some(deadline)
    }

    /// VRR repaint deadline: `max(last_flip + min_period_ns, commit_target_ns) - lead`.
    /// Returns `None` (start immediately) when `now` is already at or past
    /// `last_flip + min_period_ns` so late frames are never delayed.
    pub fn vrr_deadline(&self, now: u64, commit_target_ns: Option<u64>) -> Option<u64> {
        self.vrr_deadline_with_lead(now, commit_target_ns, self.lead())
    }

    pub fn vrr_deadline_with_lead(
        &self,
        now: u64,
        commit_target_ns: Option<u64>,
        lead_ns: u64,
    ) -> Option<u64> {
        let last_flip = self.last_flip?;
        if self.period == 0 {
            return None;
        }
        let min_present = last_flip.saturating_add(self.period);
        if now >= min_present {
            return None;
        }
        let target = commit_target_ns.map_or(min_present, |target| min_present.max(target));
        let deadline = target.saturating_sub(lead_ns.min(cap(self.period)));

        (deadline > now).then_some(deadline)
    }

    pub fn next_vblank(&self, now: u64) -> u64 {
        if self.period == 0 {
            return now;
        }
        if self.variable {
            return self
                .last_flip
                .map_or(now, |last| last.saturating_add(self.period).max(now));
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
mod flip_tests;
#[cfg(test)]
mod pacing_tests;
#[cfg(test)]
mod tests;
