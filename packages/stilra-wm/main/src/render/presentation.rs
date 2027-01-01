//! Presentation feedback, from the commit that asked to the frame that showed it.

use crate::render::direct::DirectState;
use crate::{
    render::views::frame::ViewsFrameState as _,
    state::{State, Surface},
    trace::{Event, Trace},
};
use wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::{
    Kind, WpPresentationFeedback,
};
use wayland_server::{Resource, protocol::wl_output};

const SECOND: u64 = 1_000_000_000;

/// Presentation behaviour of the surface.
pub trait PresentationSurface {
    fn cache_feedback(&mut self, trace: &mut Trace);
    fn commit_feedback(&mut self, trace: &mut Trace);
    fn ready_feedback(&self) -> bool;
    fn submitted_feedback(&self) -> bool;
    /// Retire an abandoned renderer submission without touching newer feedback.
    fn discard_submitted_feedback(&mut self, trace: &mut Trace);
    fn submit_feedback(&mut self, zero_copy: bool);
    /// The surface moved to another monitor before the frame it was submitted with was
    /// shown: the next frame there reports its feedback.
    fn recall_feedback(&mut self);
    /// Hand ready feedback of a hidden captured surface to the capture frame.
    fn submit_captured_feedback(&mut self);
    /// Runs every wake. Leave quiet hidden surfaces untouched.
    /// Returns `true` when any queued presentation feedback was discarded.
    fn hide_feedback(&mut self, trace: &mut Trace) -> bool;
    fn destroy_feedback(&mut self, trace: &mut Trace);
}

impl PresentationSurface for Surface {
    fn cache_feedback(&mut self, trace: &mut Trace) {
        let f = &mut self.frames.presentation;
        discard(&mut f.cached, self.id, trace);
        std::mem::swap(&mut f.cached, &mut f.pending);
    }

    fn commit_feedback(&mut self, trace: &mut Trace) {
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

    #[inline]
    fn ready_feedback(&self) -> bool {
        !self.frames.presentation.ready.is_empty()
    }

    #[inline]
    fn submitted_feedback(&self) -> bool {
        !self.frames.presentation.submitted.is_empty()
    }

    fn discard_submitted_feedback(&mut self, trace: &mut Trace) {
        self.frames.timing.submitted = false;
        discard(&mut self.frames.presentation.submitted, self.id, trace);
    }

    fn submit_feedback(&mut self, zero_copy: bool) {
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

    fn recall_feedback(&mut self) {
        let presentation = &mut self.frames.presentation;

        if !presentation.submitted.is_empty() {
            presentation.submitted.append(&mut presentation.ready);
            std::mem::swap(&mut presentation.submitted, &mut presentation.ready);
        }

        self.frames.timing.ready |= std::mem::take(&mut self.frames.timing.submitted);
    }

    fn submit_captured_feedback(&mut self) {
        if self.frames.presentation.submitted.is_empty() {
            std::mem::swap(
                &mut self.frames.presentation.submitted,
                &mut self.frames.presentation.ready,
            );
        }
    }

    #[inline]
    fn hide_feedback(&mut self, trace: &mut Trace) -> bool {
        if self.rect.is_some() {
            return false;
        }

        if self.frames.timing.ready || self.frames.timing.submitted {
            self.frames.timing.ready = false;
            self.frames.timing.submitted = false;
        }

        let mut discarded = false;

        if !self.captured && self.ready_feedback() {
            discard(&mut self.frames.presentation.ready, self.id, trace);
            discarded = true;
        }

        if !self.captured && self.submitted_feedback() {
            discard(&mut self.frames.presentation.submitted, self.id, trace);
            discarded = true;
        }

        discarded
    }

    fn destroy_feedback(&mut self, trace: &mut Trace) {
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
                .filter(|output| Some(crate::output::outputs::output_id(output)) == id),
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

/// Presentation behaviour of the compositor.
pub trait PresentationState {
    fn submit_feedback(&mut self);
}

impl PresentationState for State {
    fn submit_feedback(&mut self) {
        let direct = self.present_path() == crate::render::direct::PresentPath::Direct;

        let scope = self.frame_scope();
        let cursor = self.pointer.cursor.surface();

        for surface in &mut self.surfaces {
            if !scope.take(surface, cursor == Some(&surface.obj)) {
                continue;
            }

            // prepare_present retains only the client image backing this output.
            surface.submit_feedback(direct && surface.held.is_some());
        }
    }
}
