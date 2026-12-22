use crate::{handlers::presentation::Frame, state::State, trace::Event};
use stilra_sys_display::drm::FlipEvent;
pub(super) use wm_kms::timing::{Timing, note_flip_event, timestamp};

pub(super) fn submit(state: &mut State) {
    submit_with(state, false);
}

/// A composed frame was queued: its content is latched, so with `early-frame-callbacks`
/// the visible surfaces get `done` now instead of at the flip. Only the frame that
/// carries the commits may do this; cursor-plane and vblank-only submits use `submit`.
pub(super) fn submit_composed(state: &mut State) {
    // opt-switch: owner=lead since=2026-12-16
    let early = stilra_sys::opt!("early-frame-callbacks");
    if early {
        stilra_sys::opt_active!("early-frame-callbacks");
    }
    submit_with(state, early);
}

fn submit_with(state: &mut State, early: bool) {
    let now = stilra_sys::time::monotonic_ns();
    let seq = state.clock.seq;
    state.sync.release.submit();
    state.submit_feedback();

    if early {
        let scope = state.frame_scope();
        state.flush_motion_with_callbacks(|surface| {
            if scope.shows(surface, false) {
                surface.frames.committed
            } else {
                0
            }
        });
    }

    let overview = state.render.anim.overview.visible();
    let hidden = state.occluded_ids();
    let cursor = state.pointer.cursor.surface();
    let scope = state.frame_scope();

    for surface in &mut state.surfaces {
        let pointer = cursor == Some(&surface.obj);

        if !scope.take(surface, pointer) {
            continue;
        }

        if !surface.callback_visible(&hidden, overview, pointer) {
            surface.frames.submitted = surface.frames.vblank;
        } else if early {
            // Everything committed so far was composed into this frame. Later
            // commits wait for the next one; the flip then finds nothing to resend.
            let count = surface.frames.committed;
            if count > 0 {
                let _callbacks =
                    stilra_trace::profile::span!("kms-frame-callbacks", [seq, 0, 0, 0]);
                send_callbacks(surface, count, now);
            }
            surface.frames.vblank = 0;
            surface.frames.submitted = 0;
        } else {
            surface.frames.submitted = surface.frames.committed;
        }
    }

    state.callbacks.occlusion.recycle(hidden);
}

pub(super) fn callbacks_only(state: &State) -> bool {
    let scope = state.frame_scope();

    !state.sync.release.pending()
        && !state.surfaces.iter().any(|surface| {
            surface.rect.is_some()
                && scope.shows(surface, false)
                && (surface.frames.timing.ready || surface.ready_feedback())
        })
}

pub(super) fn submit_callback_vblank(state: &mut State) {
    let overview = state.render.anim.overview.visible();
    let hidden = state.occluded_ids();
    let cursor = state.pointer.cursor.surface();
    let scope = state.frame_scope();

    for surface in &mut state.surfaces {
        let pointer = cursor == Some(&surface.obj);

        if scope.take(surface, pointer) && surface.callback_visible(&hidden, overview, pointer) {
            surface.frames.vblank = surface.frames.committed;
            surface.frames.submitted = surface.frames.vblank;
        }
    }

    state.callbacks.occlusion.recycle(hidden);
}

pub(super) fn complete_callback_vblank(state: &mut State, event: &FlipEvent) {
    let ns = timestamp(event);
    state.trace.push(Event::Number("kms-vblank-ns", ns));
    state.signal_release_points();

    // The flip can complete first at the same refresh.
    let advance = event
        .sequence
        .wrapping_sub(state.clock.presentation_seq as u32);

    if advance <= i32::MAX as u32 {
        state.clock.presentation_seq += u64::from(advance);
    }

    let scope = state.frame_scope();
    state.flush_motion_with_callbacks(|surface| {
        if scope.took(surface) {
            surface.frames.vblank
        } else {
            0
        }
    });

    for surface in state
        .surfaces
        .iter_mut()
        .filter(|surface| scope.took(surface))
    {
        let count = std::mem::take(&mut surface.frames.vblank);
        surface.frames.submitted -= count;
        send_callbacks(surface, count, ns);
    }
}

pub(super) fn cancel_callback_vblank(state: &mut State) {
    let scope = state.frame_scope();

    for surface in state
        .surfaces
        .iter_mut()
        .filter(|surface| scope.took(surface))
    {
        surface.frames.submitted -= std::mem::take(&mut surface.frames.vblank);
    }
}

pub(super) fn complete(state: &mut State, event: &FlipEvent, refresh_mhz: i32, asynchronous: bool) {
    let ns = timestamp(event);

    if event.page_flip {
        state.render.anim.session_presented(event.user_data);
        state.lock_frame_shown(event.user_data);
        state.trace.push(Event::Number("present", event.user_data));
        state.trace.push(Event::Number("present_kernel_ns", ns));
        let period = state.drawn_output().refresh_period_ns();

        if let Some((elapsed, missed)) = super::frame_trace::complete(event.user_data, ns, period) {
            let now = stilra_sys::time::monotonic_ns();
            state
                .diagnostics
                .capture
                .frame(now, elapsed, period, missed);
        }
    } else {
        state.trace.push(Event::Number("kms-vblank-ns", ns));
    }

    let frame = Frame::kms(
        ns,
        event.sequence,
        &mut state.clock.presentation_seq,
        refresh_mhz,
        event.page_flip,
        asynchronous,
    );

    let _feedback =
        stilra_trace::profile::span!("presentation-feedback", [event.user_data, 0, 0, 0]);

    let scope = state.frame_scope();
    state.flush_motion_with_callbacks(|surface| {
        if scope.took(surface) {
            surface.frames.submitted
        } else {
            0
        }
    });

    for surface in state
        .surfaces
        .iter_mut()
        .filter(|surface| scope.took(surface))
    {
        if state.views.several() {
            frame.complete_on(
                surface,
                &state.displays.wl,
                surface.frames.monitor,
                &mut state.trace,
            );
        } else {
            frame.complete(surface, &state.displays.wl, &mut state.trace);
        }

        let count = std::mem::take(&mut surface.frames.submitted);
        surface.frames.vblank = 0;
        if count > 0 {
            let _callbacks =
                stilra_trace::profile::span!("kms-frame-callbacks", [event.user_data, 0, 0, 0]);
            send_callbacks(surface, count, ns);
        }
    }
}

fn send_callbacks(surface: &mut crate::state::Surface, count: usize, ns: u64) {
    surface.frames.committed -= count;

    for callback in surface.frames.callbacks.drain(..count) {
        callback.done((ns / 1_000_000) as u32);
    }
}

#[cfg(feature = "unit-tests")]
pub(crate) mod tests;

#[cfg(feature = "unit-tests")]
mod early_tests;

#[cfg(feature = "unit-tests")]
mod lock_tests;
