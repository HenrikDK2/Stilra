use crate::backend::kms::head::Company;
use crate::backend::kms::plan::Result;
use crate::backend::kms::scanout::retirement::scanout_modeset;
use crate::backend::kms::vblank::Vblank;
use crate::backend::kms::{FlipMode, Head, Session, frame_trace, timing};
use crate::commit::dmabuf::release::DmabufReleaseStateOps as _;
use crate::render::gpu::capture::CaptureStateOps as _;
use crate::render::gpu::lost::GpuLostPeerState as _;
use crate::render::gpu::options::GpuOptionsRenderer;
use crate::render::views::ViewsState as _;
use crate::state::State;
use crate::trace::Event;
use stilra_sys_display::drm::FlipEvent;

impl Session<'_> {
    pub(in crate::backend::kms::dispatch) fn drm_events(
        &mut self,
        state: &mut State,
    ) -> Result<()> {
        let card = self.head.plan.card.clone();

        for event in card.read_events(&mut [0; 4096])? {
            let event = event?;

            let Some(head) = self.heads_mut().find(|head| head.plan.crtc == event.crtc) else {
                continue;
            };

            state.in_view(head.output, |state| head.drm_event(&event, state));

            let landed = event.crtc == self.head.plan.crtc && self.head.pending.is_none();

            if event.page_flip && landed {
                self.wait.presented();
            }
        }

        Ok(())
    }
}

impl Head<'_> {
    fn drm_event(&mut self, event: &FlipEvent, state: &mut State) {
        if complete_vblank_callback(&mut self.vblank, &mut self.pace.timing, event, state) {
            return;
        }

        if self.pending == Some(event.user_data) {
            self.flip_completed(event, state);
        }
    }

    fn flip_completed(&mut self, event: &FlipEvent, state: &mut State) {
        // A flip event we queued retires buffers and paces the next frame: it is work, so the
        // wakeup `no_work` count (dispatches that reported none) must not include it.
        stilra_sys::event::note_work();
        timing::note_flip_event(event);
        self.pending = None;
        state.finish_dma_release();

        // The fence signals before the flip it gates, so its time is known here.
        if let Some(signalled) = state.gpu_signalled(&state.sync.poll.clone(), State::gpu_lost) {
            self.pace
                .timing
                .gpu_done_after(signalled, state.gpu_client_wait());
        }

        let cursor_only = self.pointer.flip.take() == Some(event.user_data);

        if event.page_flip {
            self.first_presented = true;
            self.displayed = state.direct.presented.clone();

            // A cursor-plane commit queued nothing for the scanout to retire.
            if !cursor_only {
                self.scanout_flipped(state);
            }

            if self.company == Company::Beside {
                scanout_modeset(state, self.plan.crtc, &Ok(()));
            }
        }

        let asynchronous = event.page_flip && self.flip_mode == FlipMode::Async;

        let refresh = if self.vrr.enabled {
            0
        } else {
            self.plan.refresh_mhz()
        };

        if event.page_flip {
            self.pace.timing.flip_landed(timing::timestamp(event));
        }

        if asynchronous {
            self.pace.timing.clear_anchor();
        } else {
            self.pace
                .timing
                .observe(timing::timestamp(event), self.vrr.enabled);
        }
        timing::complete(state, event, refresh, asynchronous);
        complete_kms_staging(
            state,
            !state.dirty.is_empty() || self.pace.due || self.pace.deadline.is_some(),
        );
    }

    /// The repaint timer fired. The wakeup counter counts every fire of the timer fd; the
    /// `frame-repaint-wake` span exists only when a deadline was still armed. A fire whose
    /// deadline was cancelled or reset meanwhile (`cancel_repaint`, a session reset) counts as
    /// a wakeup with no span and no work, so wakeups >= spans by exactly those stale fires. A pause
    /// or output change earlier in the same batch does that, and must not end the session.
    pub(in crate::backend::kms::dispatch) fn repaint_wake(
        &mut self,
        state: &mut State,
    ) -> Result<()> {
        if !self.pace.timer.expired()? {
            return Ok(());
        }

        if let Some(deadline) = self.pace.deadline.take() {
            self.pace.due = true;
            // This wake starts the frame's composition: the flip event paced it,
            // the deadline lets later commits and pointer motion into the frame.
            stilra_sys::event::note_work();
            self.pace.timing.wake(deadline);
            self.pace.timing.woke(stilra_sys::time::monotonic_ns());
            frame_trace::wake(state.clock.seq.wrapping_add(1), deadline, || {
                self.pace.timing.next_vblank(deadline)
            });
            state
                .trace
                .push(Event::Number("kms-repaint-deadline", deadline));
        }

        Ok(())
    }
}

pub(super) fn complete_vblank_callback(
    vblank: &mut Vblank,
    timing: &mut timing::Timing,
    event: &FlipEvent,
    state: &mut State,
) -> bool {
    if !vblank.complete(event) {
        return false;
    }

    // A callback-only vblank event delivers frame callbacks and paces the next refresh:
    // it is work, so the wakeup `no_work` count must not include it.
    stilra_sys::event::note_work();
    timing.observe_callback(timing::timestamp(event));
    timing::complete_callback_vblank(state, event);
    true
}

pub(super) fn complete_kms_staging(state: &mut State, frame_follows: bool) {
    let extra =
        (!frame_follows)
            .then(|| {
                state.render.gpu.as_ref().and_then(|gpu| {
                    gpu.idle_import_deadline(state, stilra_sys::time::monotonic_ns())
                })
            })
            .flatten();
    if let Some(gpu) = &mut state.render.gpu
        && let Err(error) = gpu
            .core
            .staging_completed(&state.sync.poll, frame_follows, extra)
    {
        stilra_log::warn!("kms", "gpu staging idle timer: {error}");
    }
}
