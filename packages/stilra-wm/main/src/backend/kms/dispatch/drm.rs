use crate::backend::kms::head::Company;
use crate::backend::kms::scanout::retirement::scanout_modeset;
use crate::backend::kms::vblank::Vblank;
use crate::backend::kms::{head::Head, session::Session, timing};
use crate::commit::dmabuf::release::DmabufReleaseStateOps as _;
use crate::render::gpu::lost::GpuLostPeerState as _;
use crate::render::gpu::staging::GpuStagingRenderer;
use crate::render::views::ViewsState as _;
use crate::state::State;
use stilra_sys_display::drm::FlipEvent;
use wm_kms::plan::Result;
use wm_render::gpu_capture::CaptureStateOps as _;
use wm_scanout_model::flip_mode::FlipMode;

pub(crate) fn drm_events(session: &mut Session<'_>, state: &mut State) -> Result<()> {
    let card = session.head.plan.card.clone();

    for event in card.read_events(&mut [0; 4096])? {
        let event = event?;

        let Some(head) = session
            .heads_mut()
            .find(|head| head.plan.crtc == event.crtc)
        else {
            continue;
        };

        state.in_view(head.output, |state| drm_event(head, &event, state));

        let landed = event.crtc == session.head.plan.crtc && session.head.pending.is_none();

        if event.page_flip && landed {
            session.wait.presented();
        }
    }

    Ok(())
}

fn drm_event(head: &mut Head<'_>, event: &FlipEvent, state: &mut State) {
    if complete_vblank_callback(&mut head.vblank, &mut head.pace.timing, event, state) {
        return;
    }

    if head.pending == Some(event.user_data) {
        flip_completed(head, event, state);
    }
}

fn flip_completed(head: &mut Head<'_>, event: &FlipEvent, state: &mut State) {
    // A flip event we queued retires buffers and paces the next frame: it is work, so the
    // wakeup `no_work` count (dispatches that reported none) must not include it.
    stilra_sys::event::note_work();
    timing::note_flip_event(event);
    head.pending = None;
    state.finish_dma_release();

    // The fence signals before the flip it gates, so its time is known here.
    if let Some(signalled) = state.gpu_signalled(&state.sync.poll.clone(), State::gpu_lost) {
        head.pace
            .timing
            .gpu_done_after(signalled, state.gpu_client_wait());
    }

    let cursor_only = head.pointer.flip.take() == Some(event.user_data);

    if event.page_flip {
        head.first_presented = true;
        head.displayed = state.direct.presented.clone();

        // A cursor-plane commit queued nothing for the scanout to retire.
        if !cursor_only {
            head.scanout_flipped(state);
        }

        if head.company == Company::Beside {
            scanout_modeset(state, head.plan.crtc, &Ok(()));
        }
    }

    let asynchronous = event.page_flip && head.flip_mode == FlipMode::Async;

    let refresh = if head.vrr.enabled {
        0
    } else {
        head.plan.refresh_mhz()
    };

    if event.page_flip {
        head.pace.timing.flip_landed(timing::timestamp(event));
    }

    if asynchronous {
        head.pace.timing.clear_anchor();
    } else {
        head.pace
            .timing
            .observe(timing::timestamp(event), head.vrr.enabled);
    }
    timing::complete(state, event, refresh, asynchronous);
    complete_kms_staging(
        state,
        !state.dirty.is_empty() || head.pace.due || head.pace.deadline.is_some(),
    );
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

#[cfg(feature = "unit-tests")]
mod tests;
