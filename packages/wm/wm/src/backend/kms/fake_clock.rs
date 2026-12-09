//! Device-free repaint and flip events on an absolute monotonic clock.

mod compose;
mod controls;
mod profile_test;
mod refresh;
mod seat;

use super::{Options, Phase, plan::vrr, timing};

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
    measure: bool,
    drag_stall: Option<Duration>,
    profile_test: Option<profile_test::Delay>,
    /// Simulated render time of every full frame (`WM_TEST_GPU_LATENCY_MS`): the fence
    /// signals this long after submit, so lead, demand and cursor-only frames are exercisable.
    gpu_latency: Option<Duration>,
}

impl Options {
    pub(crate) fn fake_clock(&self, refresh: u32) -> Option<Clock> {
        if !self.fake.as_ref().is_some_and(|device| device.clock) {
            return None;
        }

        let refresh_mhz = refresh as i32 * 1000;

        Some(Clock {
            timing: timing::Timing::new(refresh_mhz),
            phase: Phase::Active,
            seat: None,
            controls: None,
            vrr: vrr::Plan::fake(self),
            enabled: false,
            refresh_mhz,
            wake: None,
            callback_timer: None,
            callback_at: None,
            last_vblank: None,
            sequence: 0,
            cursor: None,
            cursor_generation: 0,
            measure: std::env::var_os("WM_BENCH_COMPOSE").is_some(),
            drag_stall: std::env::var("WM_TEST_KMS_DRAG_STALL_MS")
                .ok()
                .and_then(|value| value.parse::<u64>().ok())
                .filter(|millis| *millis != 0)
                .map(Duration::from_millis),
            profile_test: profile_test::Delay::from_env(),
            gpu_latency: profile_test::gpu_latency_from_env(),
        })
    }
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

        if let Some(directory) = std::env::var_os("WM_TEST_KMS_NODES") {
            self.controls = Some(controls::Controls::new(directory.into(), poll)?);
        }

        Ok(())
    }

    pub(in crate::backend) fn nodes(
        &mut self,
        poll: &Poll,
        state: &mut State,
        timer: &Timer,
    ) -> io::Result<()> {
        let Some(controls) = &mut self.controls else {
            return Ok(());
        };

        if !controls.watch.changed()? {
            return Ok(());
        }

        let pause = controls.directory.join("paused").exists();

        if pause && self.phase == Phase::Active {
            controls.remove(state);
            state.reset_input();
            self.phase.pause(
                self.callback_at.is_some()
                    || matches!(self.wake, Some(Wake::Fence | Wake::Complete { .. })),
            );

            if self.phase == Phase::Paused || matches!(self.wake, Some(Wake::Repaint(_))) {
                self.wake = None;
                timer.set_at(0)?;
            }

            if self.phase == Phase::Paused {
                note_pause(state);
            } else {
                eprintln!("fake KMS draining");
            }
        }

        if let Some(Wake::Complete { at, held, .. }) = &mut self.wake
            && *held
            && !controls.hold_flip()
        {
            timer.set_at(*at)?;
            *held = false;
        }

        if !pause && self.phase == Phase::Paused {
            self.resume(state);
        }

        if self.phase == Phase::Active
            && let Some(controls) = &mut self.controls
        {
            controls.reconcile(poll, state)?;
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

    pub(in crate::backend) fn draw(&mut self, state: &mut State, timer: &Timer) -> io::Result<()> {
        if matches!(self.wake, Some(Wake::Fence)) && !state.gpu_busy() {
            stilra_trace::profile::instant!("frame-gpu-fence", [state.seq, 0, 0, 0]);

            // The fake loop sees the render fence here, where a KMS loop sees `CAPTURE`.
            if state.gpu.is_some() {
                let now = monotonic_ns();
                stilra_trace::profile::instant!("frame-fence-signalled", [state.seq, now, 0, 0]);
                self.timing.gpu_done(now);
            }

            if state.gpu.is_none() {
                crate::backend::headless::compose(state, self.measure);
            }

            return self.commit_flip(state.seq, timer, true);
        }

        if self.phase != Phase::Active || self.wake.is_some() {
            return Ok(());
        }

        let enabled = self.vrr.enabled(state);
        let flip = enabled != self.enabled
            || !state.dirty.is_empty()
            || self.cursor_generation != state.cursor.generation()
            || self.cursor != Some(state.kms_cursor_rect((0, 0)));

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
            super::frame_trace::scheduled(state.seq.wrapping_add(1), at, self.timing.lead());
            self.wake = Some(Wake::Repaint(at));
            return Ok(());
        }

        self.submit(state, timer, flip, enabled)
    }

    fn submit(
        &mut self,
        state: &mut State,
        timer: &Timer,
        flip: bool,
        enabled: bool,
    ) -> io::Result<()> {
        let mut full_frame = false;

        if flip {
            if enabled != self.enabled || self.sequence == 0 {
                state
                    .trace
                    .push(Event::Number("kms-vrr", u64::from(enabled)));
            }

            let cursor = state.kms_cursor_rect((0, 0));
            let generation = state.cursor.generation();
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
        timing::submit(state);

        if state.gpu_busy() {
            // The GPU frame's demand completes when its fence is seen in `draw`.
            self.timing.compose_done(monotonic_ns());
            self.wake = Some(Wake::Fence);
            return Ok(());
        }

        if full_frame && state.gpu.is_some() {
            // The renderer finished inside compose (lavapipe): the fence was already signalled
            // when first observed, which is now.
            let now = monotonic_ns();
            stilra_trace::profile::instant!("frame-fence-signalled", [state.seq, now, 0, 0]);
            self.timing.compose_done(now);
            self.timing.gpu_done(now);
        }

        // Only the software fake has no real fence: a GPU renderer signals its own, and
        // faking a second one here hung the vulkan fake clock.
        if let Some(latency) = self.gpu_latency
            && full_frame
            && state.gpu.is_none()
        {
            // Like a real GPU frame: demand is recorded when the render fence signals.
            let now = monotonic_ns();
            self.timing.compose_done(now);
            timer.set_at(now + latency.as_nanos() as u64)?;
            self.wake = Some(Wake::TestGpu(state.seq));
            return Ok(());
        }

        self.commit_flip(state.seq, timer, flip)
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
                super::frame_trace::wake(state.seq.wrapping_add(1), at, || {
                    self.timing.next_vblank(at)
                });
                state.trace.push(Event::Number("kms-repaint-deadline", at));
                self.submit(state, timer, true, self.vrr.enabled(state))?;
            }
            Some(Wake::TestGpu(sequence)) => self.test_gpu_ready(sequence, timer)?,
            Some(Wake::Complete { at, flip, .. }) => {
                if flip && let Some(seat) = &mut self.seat {
                    seat.presented();
                }

                let event = self.event(state.seq, at, flip);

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

    fn resume(&mut self, state: &mut State) {
        self.phase = Phase::Active;
        self.timing = timing::Timing::new(self.refresh_mhz);
        state.dirty.add(state.bounds());
        state.trace.push(Event::Number("kms-resume", state.seq));
        eprintln!("fake KMS resumed");
    }
}

fn note_pause(state: &mut State) {
    state.trace.push(Event::Number("kms-pause", state.seq));
    eprintln!("fake KMS paused");
}
