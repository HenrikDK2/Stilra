use crate::handlers::*;
use crate::{
    state::Surface,
    trace::{Event, Trace},
};

use wayland_protocols::wp::presentation_time::server::{wp_presentation, wp_presentation_feedback};
use wp_presentation_feedback::{Kind, WpPresentationFeedback};

const SECOND: u64 = 1_000_000_000;
/// Most uncommitted presentation feedback objects queued on one surface.
const MAX_PENDING_FEEDBACK: usize = 64;

pub fn register(d: &DisplayHandle) {
    d.create_global::<State, wp_presentation::WpPresentation, _>(2, ());
}

global!(wp_presentation::WpPresentation, |_s, obj| {
    obj.clock_id(1); // Linux CLOCK_MONOTONIC
});
requests!(wp_presentation_feedback::WpPresentationFeedback);
fn push_pending_feedback(surface: &mut Surface, feedback: WpPresentationFeedback) -> bool {
    if surface.frames.presentation.pending.len() < MAX_PENDING_FEEDBACK {
        surface.frames.presentation.pending.push(feedback);
        true
    } else {
        feedback.discarded();
        false
    }
}

requests!(
    wp_presentation::WpPresentation,
    (),
    |s, _obj, req, _ud, init| {
        if let wp_presentation::Request::Feedback { surface, callback } = req {
            let feedback = init.init(callback, ());
            crate::handlers::pending::mark(s, &surface);

            if let Some(surface) = s.surface_mut(&surface) {
                push_pending_feedback(surface, feedback);
            } else {
                feedback.discarded();
            }
        }
    }
);

#[derive(Default)]
pub struct Feedback {
    pub(crate) pending: Vec<WpPresentationFeedback>,
    pub(crate) cached: Vec<WpPresentationFeedback>,
    pub(crate) ready: Vec<WpPresentationFeedback>,
    submitted: Vec<WpPresentationFeedback>,
    submitted_zero_copy: bool,
}

impl Feedback {
    /// No feedback a commit would move or discard: only `submitted` may be waiting.
    pub(crate) fn idle(&self) -> bool {
        self.pending.is_empty() && self.cached.is_empty() && self.ready.is_empty()
    }
}

impl Surface {
    pub fn cache_feedback(&mut self, trace: &mut Trace) {
        let f = &mut self.frames.presentation;
        discard(&mut f.cached, self.id, trace);
        std::mem::swap(&mut f.cached, &mut f.pending);
    }

    pub fn commit_feedback(&mut self, trace: &mut Trace) {
        let timing = std::mem::take(self.frames.timing.slot(self.sub.is_some()));
        self.frames.timing.ready |= timing.set && self.rect.is_some();
        let f = &mut self.frames.presentation;
        discard(&mut f.ready, self.id, trace);

        let source = if self.sub.is_some() {
            &mut f.cached
        } else {
            &mut f.pending
        };
        std::mem::swap(&mut f.ready, source);
    }

    pub fn ready_feedback(&self) -> bool {
        !self.frames.presentation.ready.is_empty()
    }

    pub(crate) fn submitted_feedback(&self) -> bool {
        !self.frames.presentation.submitted.is_empty()
    }

    /// Retire an abandoned renderer submission without touching newer feedback.
    pub(crate) fn discard_submitted_feedback(&mut self, trace: &mut Trace) {
        self.frames.timing.submitted = false;
        discard(&mut self.frames.presentation.submitted, self.id, trace);
    }

    pub(crate) fn submit_feedback(&mut self, zero_copy: bool) {
        if self.rect.is_some() {
            self.frames.timing.submitted |= std::mem::take(&mut self.frames.timing.ready);

            if self.ready_feedback() {
                debug_assert!(self.frames.presentation.submitted.is_empty());
                self.frames.presentation.submitted_zero_copy = zero_copy;
                std::mem::swap(
                    &mut self.frames.presentation.submitted,
                    &mut self.frames.presentation.ready,
                );
            }
        }
    }

    /// Hand ready feedback of a hidden captured surface to the capture frame.
    pub(crate) fn submit_captured_feedback(&mut self) {
        if self.frames.presentation.submitted.is_empty() {
            std::mem::swap(
                &mut self.frames.presentation.submitted,
                &mut self.frames.presentation.ready,
            );
        }
    }

    /// Runs every wake. Leave quiet hidden surfaces untouched.
    #[inline]
    pub fn hide_feedback(&mut self, trace: &mut Trace) {
        if self.rect.is_some() {
            return;
        }

        if self.frames.timing.ready || self.frames.timing.submitted {
            self.frames.timing.ready = false;
            self.frames.timing.submitted = false;
        }

        if !self.captured && self.ready_feedback() {
            discard(&mut self.frames.presentation.ready, self.id, trace);
        }
        if !self.captured && self.submitted_feedback() {
            discard(&mut self.frames.presentation.submitted, self.id, trace);
        }
    }

    pub fn destroy_feedback(&mut self, trace: &mut Trace) {
        let f = &mut self.frames.presentation;
        discard(&mut f.pending, self.id, trace);
        discard(&mut f.cached, self.id, trace);
        discard(&mut f.ready, self.id, trace);
        discard(&mut f.submitted, self.id, trace);
    }
}

pub(crate) fn discard(feedback: &mut Vec<WpPresentationFeedback>, id: u32, trace: &mut Trace) {
    for f in feedback.drain(..) {
        if f.is_alive() {
            f.discarded();
            trace.push(Event::Number("presentation-discarded", id.into()));
        }
    }
}

pub struct Frame {
    pub ns: u64,
    seq: u64,
    refresh: u32,
    flags: Kind,
}

impl Frame {
    pub fn software(seq: &mut u64, headless_hz: Option<u32>) -> Self {
        Self::software_period(seq, headless_hz.map_or(0, |hz| SECOND / u64::from(hz)))
    }

    pub(crate) fn software_period(seq: &mut u64, period: u64) -> Self {
        *seq += 1;
        Self {
            ns: stilra_sys::time::monotonic_ns(),
            seq: *seq,
            refresh: period as u32,
            flags: Kind::empty(),
        }
    }

    pub(crate) fn set_period(&mut self, period: u64) {
        self.refresh = period as u32;
    }

    /// A frame outside the display's refresh sequence (hidden captured surfaces).
    ///
    /// Reports the last sequence without advancing it, so KMS vblank tracking stays exact.
    pub(crate) fn offscreen(seq: u64) -> Self {
        Self {
            ns: stilra_sys::time::monotonic_ns(),
            seq,
            refresh: 0,
            flags: Kind::empty(),
        }
    }

    pub fn kms(
        ns: u64,
        vblank: u32,
        seq: &mut u64,
        refresh_mhz: i32,
        flip: bool,
        asynchronous: bool,
    ) -> Self {
        *seq += u64::from(vblank.wrapping_sub(*seq as u32));

        let mut flags = if asynchronous {
            Kind::empty()
        } else {
            Kind::Vsync
        };

        if flip {
            flags |= Kind::HwClock | Kind::HwCompletion;
        }

        Self {
            ns,
            seq: *seq,
            refresh: if refresh_mhz > 0 {
                (SECOND * 1000 / refresh_mhz as u64) as u32
            } else {
                0
            },
            flags,
        }
    }

    pub fn complete(
        &self,
        surface: &mut Surface,
        outputs: &[wl_output::WlOutput],
        trace: &mut Trace,
    ) {
        self.complete_iter(surface, outputs.iter(), trace);
    }

    pub(crate) fn complete_on(
        &self,
        surface: &mut Surface,
        outputs: &[wl_output::WlOutput],
        id: Option<u32>,
        trace: &mut Trace,
    ) {
        self.complete_iter(
            surface,
            outputs
                .iter()
                .filter(|output| Some(crate::handlers::output::output_id(output)) == id),
            trace,
        );
    }

    fn complete_iter<'a>(
        &self,
        surface: &mut Surface,
        outputs: impl Iterator<Item = &'a wl_output::WlOutput> + Clone,
        trace: &mut Trace,
    ) {
        surface.frames.timing.submitted = false;
        let sec = self.ns / SECOND;
        let mut flags = self.flags;

        if surface.frames.presentation.submitted_zero_copy {
            flags |= Kind::ZeroCopy;
        }

        for f in surface.frames.presentation.submitted.drain(..) {
            if !f.is_alive() {
                continue;
            }

            for output in outputs.clone() {
                if output.is_alive() && output.id().same_client_as(&f.id()) {
                    f.sync_output(output);
                }
            }

            f.presented(
                (sec >> 32) as u32,
                sec as u32,
                (self.ns % SECOND) as u32,
                self.refresh,
                (self.seq >> 32) as u32,
                self.seq as u32,
                flags,
            );
            trace.push(Event::Number("presentation-presented", surface.id.into()));
            stilra_trace::profile::instant!(
                "surface-feedback",
                [
                    u64::from(surface.id),
                    self.ns,
                    self.seq,
                    u64::from(surface.output.unwrap_or(0)),
                ]
            );
        }
    }
}

impl State {
    pub fn submit_feedback(&mut self) {
        let direct = self.present_path() == crate::render::direct::PresentPath::Direct;

        for surface in &mut self.surfaces {
            // prepare_present retains only the client image backing this output.
            surface.submit_feedback(direct && surface.held.is_some());
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use std::{os::unix::net::UnixStream, sync::Arc};

    #[stilra_unit::test]
    fn pending_feedback_is_capped_and_overflow_is_discarded() {
        let mut scene = crate::testing::scene::Scene::new(1);
        let idx = scene.surface(0, 1);
        let mut handle = scene.display.handle();
        let (server, _peer) = UnixStream::pair().unwrap();
        let origin = crate::capture::policy::Origin::new(&server, &scene.state.consent.policy);
        let client = handle.insert_client(server, Arc::new(origin)).unwrap();

        for _ in 0..MAX_PENDING_FEEDBACK {
            let fb = client
                .create_resource::<WpPresentationFeedback, _, State>(&handle, 1, ())
                .unwrap();
            assert!(push_pending_feedback(&mut scene.state.surfaces[idx], fb));
        }
        let extra = client
            .create_resource::<WpPresentationFeedback, _, State>(&handle, 1, ())
            .unwrap();
        assert!(!push_pending_feedback(
            &mut scene.state.surfaces[idx],
            extra
        ));
        assert_eq!(
            scene.state.surfaces[idx].frames.presentation.pending.len(),
            MAX_PENDING_FEEDBACK
        );
    }
}
