//! Post-dispatch frame settlement, draw, and client flush for one live pass.

use super::{Live, Pass, Result, Source};
use crate::commit::dmabuf::fence::acquire::DmabufFenceAcquireStateOps as _;
use crate::commit::shm_warm::ShmWarmStateOps as _;
use crate::commit::timing::TimingStateOps as _;
use crate::handlers::pass::PassState as _;
use crate::render::frame_callbacks::overdue::FrameCallbacksOverdueState as _;
use crate::{backend, profile};
use wm_capture_ops::flush::FlushCaptures as _;
use wm_ops_base::diagnostics::mapping::MappingState as _;
use wm_render::gpu_capture::CaptureStateOps as _;
use wm_window_ops::overview::OverviewControlState as _;
use wm_xwayland_ops::host::XwmState;

impl Live<'_, '_> {
    /// Follows up on the events before the frame is decided.
    pub(super) fn settle(&mut self, pass: &Pass, serial: u32, seq: u64) -> Result {
        profile::Control::apply_toggle(self.profile.as_mut(), self.state);
        let quiet = pass.source == Source::Maintenance
            || self
                .state
                .callbacks_quiet(pass.source == Source::Callbacks, serial, seq);
        if pass.x_sync
            && !quiet
            && let Some(x) = self.xserver
        {
            x.update(&mut XwmState(self.state), self.poll, 0)?;
        }

        wm_backend_loop::resume::step(
            (self.devices.as_ref(), self.poll, self.watchdog.as_ref()),
            self.kms,
            self.kms_options,
            self.state,
        )?;
        self.hdr.step(
            (self.devices, self.kms, self.poll, self.watchdog),
            (self.kms_options, self.state),
        );
        self.state.schedule_commits()?;

        Ok(())
    }

    pub(super) fn draw(&mut self, pass: &Pass, serial: u32, seq: u64) -> Result {
        // PERF: skip `before_draw` and `flush_clients` on quiet maintenance,
        // pure callback-only Wayland turns, or pure coalesced-in-place evdev
        // passes with no pending protocol work.
        let maintenance_quiet =
            pass.source == Source::Maintenance && self.state.maintenance_quiet(serial, seq);
        let callbacks_quiet =
            self.state
                .callbacks_quiet(pass.source == Source::Callbacks, serial, seq);
        let evdev_only = pass.source == Source::Evdev;
        if !(maintenance_quiet
            || callbacks_quiet
            || self.state.evdev_quiet(evdev_only, serial, seq))
        {
            self.state.before_draw(self.handle);
        }

        if self.state.has_fresh_gpu_capture() {
            self.state.flush_capture();
        }

        profile::Control::stall_next_frame(self.profile.as_mut(), self.state);
        wm_session_api::latency::phase(wm_session_api::latency::DRAW, pass.last_token);
        let input = self.state.pending_input(serial, self.display);
        backend::draw(
            (self.kms, self.headless),
            (self.state, self.poll),
            self.devices.is_some(),
            input,
        )?;
        self.state.settle_overview_pointer();
        profile::Control::flush_captures(self.profile.as_ref(), self.state);
        self.state.schedule_diagnostics();
        self.startup
            .take_if(|_| self.kms.as_ref().is_some_and(|active| active.presented()));
        self.state.flush_capture();
        self.headless.finish_dump(self.state)?;
        if self.state.needs_client_flush(
            serial,
            seq,
            evdev_only,
            maintenance_quiet || callbacks_quiet,
        ) {
            self.state.flush_client_events(self.display)?;
        }

        self.state.settle_shm();
        self.state.settle_fence_timer();
        self.state.watch_overdue_frames()?;
        stilra_sys::file_limit::restock();

        Ok(())
    }
}
