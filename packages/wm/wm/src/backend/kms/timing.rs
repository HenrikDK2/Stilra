use crate::{handlers::presentation::Frame, state::State, trace::Event};
use stilra_sys_display::drm::FlipEvent;

const INITIAL_LEAD_NS: u64 = 4_000_000;
const MIN_LEAD_NS: u64 = 2_000_000;
const MARGIN_NS: u64 = 500_000;
const MISS_BUMP_NS: u64 = 1_000_000;
const DECAY_NS: u64 = 50_000;
const WINDOW: usize = 64;

/// Largest lead: 70 % of the period. The p99 of wake delay + compose + GPU completion
/// exceeds half a period on busy frames; the lead only exceeds the demand it measured,
/// so a quiet scene decays back (`DECAY_NS`).
fn cap(period: u64) -> u64 {
    (period / 10 * 7).max(MIN_LEAD_NS)
}

/// Recent frame demand as an adaptive repaint lead. A sample is the time from the
/// repaint deadline to the frame being ready: timer wake delay, CPU compose and, for a
/// GPU frame, completion of the render fence. Software frames have no fence term.
struct Lead {
    samples: [u64; WINDOW],
    next: usize,
    len: usize,
    held: u64,
}

impl Lead {
    fn new() -> Self {
        Self {
            samples: [0; WINDOW],
            next: 0,
            len: 0,
            held: INITIAL_LEAD_NS,
        }
    }

    /// Rises at once, decays by `DECAY_NS` per frame.
    fn push(&mut self, demand: u64, period: u64) {
        self.samples[self.next] = demand;
        self.next = (self.next + 1) % WINDOW;
        self.len = (self.len + 1).min(WINDOW);
        self.held = self.target(period).max(self.held.saturating_sub(DECAY_NS));
    }

    fn target(&self, period: u64) -> u64 {
        let mut sorted = self.samples;
        let sorted = &mut sorted[..self.len];
        sorted.sort_unstable();
        let p99 = sorted.get((self.len * 99).div_ceil(100).saturating_sub(1));

        p99.map_or(INITIAL_LEAD_NS, |p99| p99 + MARGIN_NS)
            .clamp(MIN_LEAD_NS, cap(period))
    }

    fn get(&self, period: u64) -> u64 {
        self.held.clamp(MIN_LEAD_NS, cap(period))
    }
}

/// Fixed refresh grid anchored by the latest synchronized DRM completion.
#[derive(Default)]
pub(super) struct Timing {
    anchor: Option<u64>,
    period: u64,
    lead: Option<Lead>,
    armed: Option<u64>,
    expected: Option<u64>,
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

    /// The repaint was a cursor-plane commit: nothing was composed to measure.
    pub fn cursor_only(&mut self) {
        self.armed = None;
        self.gpu = None;
        self.expected = None;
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
        self.sample(ready - deadline);
    }

    /// A flip landing a refresh late means the lead was too short, whatever we measured.
    pub fn flip_landed(&mut self, timestamp: u64) {
        // The fence report never arrived (it signals before the flip); keep the CPU part.
        if let Some(frame) = self.gpu.take() {
            self.demand(frame.deadline, frame.woke, frame.done, frame.done);
        }

        if let Some(expected) = self.expected.take()
            && timestamp > expected + self.period / 2
        {
            self.sample(self.lead() + MISS_BUMP_NS);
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
        let elapsed = now.saturating_sub(anchor);
        let vblank = now + self.period - elapsed % self.period;
        let deadline = vblank - lead_ns.min(cap(self.period));

        (deadline > now).then_some(deadline)
    }

    pub fn next_vblank(&self, now: u64) -> u64 {
        let anchor = self.anchor.unwrap_or(now);

        now + self.period - now.saturating_sub(anchor) % self.period
    }

    pub fn predicted(&self) -> u64 {
        self.anchor
            .map_or(0, |_| self.next_vblank(stilra_sys::time::monotonic_ns()))
    }

    pub fn after_anchor(&self) -> Option<u64> {
        self.anchor.map(|anchor| anchor + self.period)
    }
}

pub(super) fn timestamp(event: &FlipEvent) -> u64 {
    u64::from(event.seconds) * 1_000_000_000 + u64::from(event.microseconds) * 1000
}

pub(super) fn note_flip_event(event: &FlipEvent) {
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

pub(super) fn submit(state: &mut State) {
    state.dma_release.submit();
    state.submit_feedback();
    let overview = state.render.anim.overview.visible();
    let hidden = state.occluded_ids();

    for surface in &mut state.surfaces {
        let visible = surface.rect.is_some() && !hidden.contains(&surface.id);
        surface.submitted_callbacks = if visible || overview && surface.mapped {
            surface.committed_callbacks
        } else {
            surface.vblank_callbacks
        };
    }

    state.occlusion.recycle(hidden);
}

pub(super) fn callbacks_only(state: &State) -> bool {
    !state.dma_release.pending()
        && !state.surfaces.iter().any(|surface| {
            surface.rect.is_some() && (surface.timing.ready || surface.ready_feedback())
        })
}

pub(super) fn submit_callback_vblank(state: &mut State) {
    let overview = state.render.anim.overview.visible();
    let hidden = state.occluded_ids();

    for surface in &mut state.surfaces {
        if surface.rect.is_some() && !hidden.contains(&surface.id) || overview && surface.mapped {
            surface.vblank_callbacks = surface.committed_callbacks;
            surface.submitted_callbacks = surface.vblank_callbacks;
        }
    }

    state.occlusion.recycle(hidden);
}

pub(super) fn complete_callback_vblank(state: &mut State, event: &FlipEvent) {
    let ns = timestamp(event);
    state.trace.push(Event::Number("kms-vblank-ns", ns));
    state.signal_release_points();

    // The flip can complete first at the same refresh.
    let advance = event.sequence.wrapping_sub(state.presentation_seq as u32);

    if advance <= i32::MAX as u32 {
        state.presentation_seq += u64::from(advance);
    }

    for surface in &mut state.surfaces {
        let count = std::mem::take(&mut surface.vblank_callbacks);
        surface.submitted_callbacks -= count;
        send_callbacks(surface, count, ns);
    }
}

pub(super) fn cancel_callback_vblank(state: &mut State) {
    for surface in &mut state.surfaces {
        surface.submitted_callbacks -= std::mem::take(&mut surface.vblank_callbacks);
    }
}

pub(super) fn complete(state: &mut State, event: &FlipEvent, refresh_mhz: i32, asynchronous: bool) {
    let ns = timestamp(event);

    if event.page_flip {
        state.trace.push(Event::Number("present", event.user_data));
        state.trace.push(Event::Number("present_kernel_ns", ns));
        let period = state.outputs[0].refresh_period_ns();

        if let Some((elapsed, missed)) = super::frame_trace::complete(event.user_data, ns, period) {
            let now = stilra_sys::time::monotonic_ns();
            state.profile_capture.frame(now, elapsed, period, missed);
        }
    } else {
        state.trace.push(Event::Number("kms-vblank-ns", ns));
    }

    let frame = Frame::kms(
        ns,
        event.sequence,
        &mut state.presentation_seq,
        refresh_mhz,
        event.page_flip,
        asynchronous,
    );

    let _feedback =
        stilra_trace::profile::span!("presentation-feedback", [event.user_data, 0, 0, 0]);

    for surface in &mut state.surfaces {
        frame.complete(surface, &state.wl_outputs, &mut state.trace);
        let count = std::mem::take(&mut surface.submitted_callbacks);
        surface.vblank_callbacks = 0;
        send_callbacks(surface, count, ns);
    }
}

fn send_callbacks(surface: &mut crate::state::Surface, count: usize, ns: u64) {
    surface.committed_callbacks -= count;

    for callback in surface.callbacks.drain(..count) {
        callback.done((ns / 1_000_000) as u32);
    }
}

#[cfg(test)]
mod tests;
