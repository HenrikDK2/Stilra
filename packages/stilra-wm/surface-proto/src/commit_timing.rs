//! `wp_fifo_v1` and `wp_commit_timing_v1`: their requests stage a constraint (`commit-apply/src/timing.rs`).
use crate::user_data::Data;
use wayland_protocols::wp::{
    commit_timing::v1::server::{
        wp_commit_timer_v1 as timer, wp_commit_timing_manager_v1 as timing,
    },
    fifo::v1::server::{wp_fifo_manager_v1 as fifo_manager, wp_fifo_v1 as fifo},
};
use wayland_server::protocol::wl_surface;
use wayland_server::{DisplayHandle, Resource};
use wl_surface::WlSurface;
use wm_state::State;

const SECOND: u64 = 1_000_000_000;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, fifo_manager::WpFifoManagerV1, _>(1, Data(()));
    display.create_global::<State, timing::WpCommitTimingManagerV1, _>(1, Data(()));
}

global!(fifo_manager::WpFifoManagerV1);

global!(timing::WpCommitTimingManagerV1);

requests!(
    fifo_manager::WpFifoManagerV1,
    Data<()>,
    |state, object, message, _data, init| {
        if let fifo_manager::Request::GetFifo { id, surface } = message {
            let fifo = init.init(id, Data(surface.clone()));
            let Some(target) = state.surface_mut(&surface) else {
                return;
            };

            if target
                .frames
                .timing
                .fifo
                .as_ref()
                .is_some_and(Resource::is_alive)
            {
                object.post_error(
                    fifo_manager::Error::AlreadyExists,
                    "surface already has a FIFO",
                );
            } else {
                target.frames.timing.fifo = Some(fifo);
            }
        }
    }
);

requests!(
    timing::WpCommitTimingManagerV1,
    Data<()>,
    |state, object, message, _data, init| {
        if let timing::Request::GetTimer { id, surface } = message {
            let timer = init.init(id, Data(surface.clone()));
            let Some(target) = state.surface_mut(&surface) else {
                return;
            };

            if target
                .frames
                .timing
                .timer
                .as_ref()
                .is_some_and(Resource::is_alive)
            {
                object.post_error(
                    timing::Error::CommitTimerExists,
                    "surface already has a timer",
                );
            } else {
                target.frames.timing.timer = Some(timer);
            }
        }
    }
);

requests!(
    fifo::WpFifoV1,
    Data<WlSurface>,
    |state, object, message, surface, _init| {
        if matches!(message, fifo::Request::Destroy) {
            return;
        }

        let Some(target) = state.surface_mut(surface).filter(|_| surface.is_alive()) else {
            object.post_error(fifo::Error::SurfaceDestroyed, "surface destroyed");
            return;
        };

        match message {
            fifo::Request::SetBarrier => target.frames.timing.pending.set = true,
            fifo::Request::WaitBarrier => target.frames.timing.pending.wait = true,
            _ => {}
        }
    }
);

requests!(
    timer::WpCommitTimerV1,
    Data<WlSurface>,
    |state, object, message, surface, _init| {
        if let timer::Request::SetTimestamp {
            tv_sec_hi,
            tv_sec_lo,
            tv_nsec,
        } = message
        {
            let Some(target) = state.surface_mut(surface).filter(|_| surface.is_alive()) else {
                object.post_error(timer::Error::SurfaceDestroyed, "surface destroyed");
                return;
            };

            let pending = &mut target.frames.timing.pending;
            let seconds = (u64::from(tv_sec_hi) << 32) | u64::from(tv_sec_lo);

            if u64::from(tv_nsec) >= SECOND {
                object.post_error(timer::Error::InvalidTimestamp, "invalid nanoseconds");
            } else if pending.at.is_some() {
                object.post_error(
                    timer::Error::TimestampExists,
                    "commit already has a timestamp",
                );
            } else {
                pending.at = Some(
                    seconds
                        .saturating_mul(SECOND)
                        .saturating_add(u64::from(tv_nsec))
                        .min(i64::MAX as u64),
                );
            }
        }
    }
);
