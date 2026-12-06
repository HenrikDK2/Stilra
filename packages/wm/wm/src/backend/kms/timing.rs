use crate::{handlers::presentation::Frame, state::State, trace::Event};
use stilra_sys::drm::FlipEvent;

const REPAINT_LEAD_NS: u64 = 4_000_000;

/// Fixed refresh grid anchored by the latest synchronized DRM completion.
#[derive(Default)]
pub(super) struct Timing {
    anchor: Option<u64>,
    period: u64,
}

impl Timing {
    pub fn new(refresh_mhz: i32) -> Self {
        Self {
            anchor: None,
            period: 1_000_000_000_000 / refresh_mhz.max(1) as u64,
        }
    }

    pub fn observe(&mut self, timestamp: u64, variable: bool) {
        self.anchor = (!variable).then_some(timestamp);
    }

    pub fn observe_event(&mut self, event: &FlipEvent, variable: bool) {
        note_flip_event(event);
        self.observe(timestamp(event), variable);
    }

    /// Repaint ahead of the next vblank, or immediately inside its lead window.
    pub fn deadline(&self, now: u64) -> Option<u64> {
        self.deadline_with_lead(now, REPAINT_LEAD_NS)
    }

    pub fn deadline_with_lead(&self, now: u64, lead_ns: u64) -> Option<u64> {
        let anchor = self.anchor?;
        let elapsed = now.saturating_sub(anchor);
        let vblank = now + self.period - elapsed % self.period;
        let deadline = vblank - lead_ns.min(self.period / 2);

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

    for surface in &mut state.surfaces {
        surface.submitted_callbacks = if surface.rect.is_some() {
            surface.committed_callbacks
        } else {
            0
        };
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
        surface.committed_callbacks -= count;

        for callback in surface.callbacks.drain(..count) {
            callback.done((ns / 1_000_000) as u32);
        }
    }
}
