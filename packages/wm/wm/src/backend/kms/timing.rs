use crate::{handlers::presentation::Frame, state::State, trace::Event};
use stilra_sys_display::drm::FlipEvent;
pub(super) use wm_kms::timing::{Timing, note_flip_event, timestamp};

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
