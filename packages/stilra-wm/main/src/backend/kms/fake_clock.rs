//! Device-free repaint and flip events on an absolute monotonic clock.

mod compose;
mod controls;
mod pause;
mod power;
mod profile_test;
mod refresh;
mod seat;
mod sim_gpu;

use super::{Options, Phase, plan::vrr, timing};
use pause::note_pause;

use crate::{state::State, trace::Event};
use std::{io, time::Duration};
use stilra_sys::{
    event::{Poll, Timer},
    time::monotonic_ns,
};

pub(crate) use controls::{NODES, POINTER};
pub(crate) const CALLBACK_VBLANK: u64 = (1 << 55) + 4;

enum Wake {
    Repaint(u64),
    Fence,
    TestGpu(u64),
    Complete { at: u64, flip: bool, held: bool },
}

pub(crate) struct Clock {
    timing: timing::Timing,
    phase: Phase,
    seat: Option<seat::Fixture>,
    controls: Option<controls::Controls>,
    vrr: vrr::Plan,
    enabled: bool,
    refresh_mhz: i32,
    wake: Option<Wake>,
    callback_timer: Option<Timer>,
    callback_at: Option<u64>,
    last_vblank: Option<u64>,
    sequence: u32,
    cursor: Option<wm_core::layout::Rect>,
    cursor_generation: u64,
    drag_stall: Option<Duration>,
    profile_test: Option<profile_test::Delay>,
    /// The simulated display's GPU time per full frame (`sim_gpu`), so lead, demand, misses
    /// and cursor-only frames are exercisable without a device.
    sim: Option<sim_gpu::Sim>,
    /// CRTC power as a real session would commit it; `kms-power` traces each change.
    power: super::power::Power,
    /// `WM_TEST_KMS_GAMMA_LUT`: simulated CRTC color tables of this size.
    gamma_lut: Option<u32>,
}

/// The fake-clock session of `--kms-fake clock`, or `None` without it.
pub(super) fn clock(options: &Options, refresh: u32) -> Option<Clock> {
    if !options.fake.as_ref().is_some_and(|device| device.clock) {
        return None;
    }

    let refresh_mhz = refresh as i32 * 1000;

    Some(Clock {
        timing: timing::Timing::new(refresh_mhz),
        phase: Phase::Active,
        seat: None,
        controls: None,
        vrr: vrr::Plan::fake(options),
        enabled: false,
        refresh_mhz,
        wake: None,
        callback_timer: None,
        callback_at: None,
        last_vblank: None,
        sequence: 0,
        cursor: None,
        cursor_generation: 0,
        drag_stall: stilra_sys::test_string!("WM_TEST_KMS_DRAG_STALL_MS")
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|millis| *millis != 0)
            .map(Duration::from_millis),
        profile_test: profile_test::Delay::from_env(),
        sim: sim_gpu::Sim::from_env(refresh_mhz),
        power: super::power::Power::default(),
        gamma_lut: crate::render::sdr_hardware::simulated_size(),
    })
}

impl Clock {
    pub(in crate::backend) fn frame_pending(&self) -> bool {
        matches!(
            self.wake,
            Some(
                Wake::Fence
                    | Wake::TestGpu(_)
                    | Wake::Repaint(_)
                    | Wake::Complete { flip: true, .. }
            )
        )
    }

    pub(in crate::backend) fn watch(&mut self, poll: &Poll) -> io::Result<()> {
        self.seat = seat::Fixture::start(poll)?;
        self.callback_timer = Some(Timer::registered(poll, CALLBACK_VBLANK)?);

        if let Some(directory) = stilra_sys::test_var!("WM_TEST_KMS_NODES") {
            self.controls = Some(controls::Controls::new(directory.into(), poll)?);
        }

        Ok(())
    }

    pub(in crate::backend) fn seat_events_pending(&self) -> bool {
        self.seat.as_ref().is_some_and(seat::Fixture::has_events)
    }

    pub(in crate::backend) fn seat_event(
        &mut self,
        state: &mut State,
        timer: &Timer,
    ) -> io::Result<()> {
        let mut seat = self
            .seat
            .take()
            .ok_or_else(|| io::Error::other("missing fake seat"))?;
        seat.dispatch(self, state, timer)?;
        self.seat = Some(seat);
        Ok(())
    }

    pub(in crate::backend) fn pointer(&mut self, state: &mut State) -> io::Result<()> {
        if let Some(controls) = &mut self.controls {
            controls.ready(state)?;
        }

        Ok(())
    }

    pub(in crate::backend) fn draw(
        &mut self,
        state: &mut State,
        timer: &Timer,
        input: Option<&mut wayland_server::Display<State>>,
    ) -> io::Result<()> {
        state.discard_blanked_damage();

        if matches!(self.wake, Some(Wake::Fence)) && !state.gpu_busy() {
            stilra_trace::profile::instant!("frame-gpu-fence", [state.clock.seq, 0, 0, 0]);

            // The fake loop sees the render fence here, where a KMS loop sees `CAPTURE`.
            if state.render.gpu.is_some() {
                let now = monotonic_ns();
                if self.sim_wait(state.clock.seq, timer, now, true)? {
                    return Ok(());
                }
                stilra_trace::profile::instant!(
                    "frame-fence-signalled",
                    [state.clock.seq, now, 0, 0]
                );
                self.timing.gpu_done(now);
            }

            return self.commit_flip(state.clock.seq, timer, true);
        }

        if self.held(state) || self.phase != Phase::Active || self.wake.is_some() {
            return Ok(());
        }

        let enabled = self.vrr.enabled(super::pacing::vrr_wants(state));
        let flip = enabled != self.enabled
            || !state.dirty.is_empty()
            || self.cursor_generation != state.pointer.cursor.generation()
            || self.cursor.is_none()
            || (self.cursor != Some(state.kms_cursor_rect((0, 0)))
                && state.cursor_motion_needs_frame());

        if self.callback_at.is_some()
            && (state.dirty.is_empty() || enabled != self.enabled || super::pacing::may_tear(state))
        {
            return Ok(());
        }

        if !flip && !state.pending_callbacks() {
            return Ok(());
        }

        if !flip && !enabled && timing::callbacks_only(state) {
            return self.arm_callback_vblank(state);
        }

        #[cfg(feature = "input-trace")]
        if flip {
            state
                .trace
                .push(Event::Number("kms-ready", self.sequence.into()));
        }

        if flip
            && !enabled
            && enabled == self.enabled
            && let Some(at) = self.repaint_deadline(monotonic_ns())
        {
            timer.set_at(self.repaint_timer_at(at))?;
            super::frame_trace::scheduled(state.clock.seq.wrapping_add(1), at, self.timing.lead());
            self.wake = Some(Wake::Repaint(at));
            return Ok(());
        }

        state.flush_before_compose(input)?;
        self.submit(state, timer, flip, enabled)
    }

    fn submit(
        &mut self,
        state: &mut State,
        timer: &Timer,
        flip: bool,
        enabled: bool,
    ) -> io::Result<()> {
        let start = monotonic_ns();
        let mut full_frame = false;

        if flip {
            if enabled != self.enabled || self.sequence == 0 {
                state
                    .trace
                    .push(Event::Number("kms-vrr", u64::from(enabled)));
            }

            let cursor = state.kms_cursor_rect((0, 0));
            let generation = state.pointer.cursor.generation();
            let cursor_only = enabled == self.enabled
                && state.dirty.is_empty()
                && self.cursor != Some(cursor)
                && self.cursor_generation == generation
                && !state.capture.blocks_direct()
                && state.move_fake_cursor_plane(cursor);
            self.cursor = Some(cursor);
            self.cursor_generation = generation;

            #[cfg(feature = "input-trace")]
            state
                .trace
                .push(Event::Number("kms-latch", self.sequence.into()));
            self.compose_frame(state, enabled, cursor_only)?;
            full_frame = !cursor_only;

            if cursor_only {
                // As on real KMS: a cursor-plane commit has no demand to measure.
                self.timing.cursor_only();
            }
        }

        self.enabled = enabled;
        if full_frame {
            timing::submit_composed(state);
        } else {
            timing::submit(state);
        }

        let now = monotonic_ns();
        if full_frame {
            self.sim_frame(start, now);
        }

        if state.gpu_busy() {
            // The GPU frame's demand completes when its fence is seen in `draw`.
            self.timing.compose_done(now);
            self.wake = Some(Wake::Fence);
            return Ok(());
        }

        if full_frame && state.render.gpu.is_some() {
            // The renderer finished inside compose (lavapipe): the fence was already signalled
            // when first observed, which is now.
            self.timing.compose_done(now);
            if self.sim_wait(state.clock.seq, timer, now, true)? {
                return Ok(());
            }
            stilra_trace::profile::instant!("frame-fence-signalled", [state.clock.seq, now, 0, 0]);
            self.timing.gpu_done(now);
        }

        // A software frame has no fence: like a GPU frame, its demand is recorded when the
        // simulated one signals.
        if full_frame
            && state.render.gpu.is_none()
            && self.sim_wait(state.clock.seq, timer, now, false)?
        {
            self.timing.compose_done(now);
            return Ok(());
        }

        self.commit_flip(state.clock.seq, timer, flip)
    }

    fn arm_flip(&mut self, timer: &Timer, flip: bool, submitted: u64) -> io::Result<()> {
        // A repaint can cross a refresh boundary before the frame is ready.
        self.timing.frame_done(submitted);

        let at = if self.enabled {
            // A variable-refresh fake accepts the next frame as soon as it is submitted.
            submitted
        } else {
            self.timing.next_vblank(submitted)
        };
        let held = flip
            && self
                .controls
                .as_ref()
                .is_some_and(controls::Controls::hold_flip);
        if held {
            eprintln!("fake KMS flip held");
        } else {
            timer.set_at(at)?;
        }

        self.wake = Some(Wake::Complete { at, flip, held });

        Ok(())
    }

    pub(in crate::backend) fn tick(&mut self, state: &mut State, timer: &Timer) -> io::Result<()> {
        match self.wake.take() {
            Some(Wake::Repaint(at)) => {
                self.timing.wake(at);
                self.timing.woke(monotonic_ns());
                super::frame_trace::wake(state.clock.seq.wrapping_add(1), at, || {
                    self.timing.next_vblank(at)
                });
                state.trace.push(Event::Number("kms-repaint-deadline", at));
                self.submit(
                    state,
                    timer,
                    true,
                    self.vrr.enabled(super::pacing::vrr_wants(state)),
                )?;
            }
            Some(Wake::TestGpu(sequence)) => self.test_gpu_ready(sequence, timer)?,
            Some(Wake::Complete { at, flip, .. }) => {
                if flip && let Some(seat) = &mut self.seat {
                    seat.presented();
                }

                let event = self.event(state.clock.seq, at, flip);

                self.timing.observe_event(&event, self.enabled);
                let refresh = if self.enabled { 0 } else { self.refresh_mhz };
                state.finish_dma_release();
                timing::complete(state, &event, refresh, false);

                self.finish_drain(state)?;
            }
            Some(Wake::Fence) => self.wake = Some(Wake::Fence),
            None => {}
        }

        Ok(())
    }
}
