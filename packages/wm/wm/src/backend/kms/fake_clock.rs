//! Device-free repaint and flip events on an absolute monotonic clock.

mod controls;
mod seat;

use super::{Options, Phase, plan::vrr, timing};

use crate::{state::State, trace::Event};
use std::{io, time::Duration};
use stilra_sys::{
    drm::FlipEvent,
    event::{Poll, Timer},
    time::monotonic_ns,
};

pub(crate) use controls::{NODES, POINTER};

enum Wake {
    Repaint(u64),
    Fence,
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
    sequence: u32,
    cursor: Option<wm_core::layout::Rect>,
    cursor_generation: u64,
    measure: bool,
    drag_stall: Option<Duration>,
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
            sequence: 0,
            cursor: None,
            cursor_generation: 0,
            measure: std::env::var_os("WM_BENCH_COMPOSE").is_some(),
            drag_stall: std::env::var("WM_TEST_KMS_DRAG_STALL_MS")
                .ok()
                .and_then(|value| value.parse::<u64>().ok())
                .filter(|millis| *millis != 0)
                .map(Duration::from_millis),
        })
    }
}

impl Clock {
    pub(in crate::backend) fn frame_pending(&self) -> bool {
        matches!(
            self.wake,
            Some(Wake::Fence | Wake::Repaint(_) | Wake::Complete { flip: true, .. })
        )
    }

    pub(in crate::backend) fn watch(&mut self, poll: &Poll) -> io::Result<()> {
        self.seat = seat::Fixture::start(poll)?;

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
            self.phase.pause(matches!(
                self.wake,
                Some(Wake::Fence | Wake::Complete { .. })
            ));

            if self.phase == Phase::Paused {
                self.wake = None;
                timer.set_at(0)?;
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
            if state.gpu.is_none() {
                crate::backend::headless::compose(state, self.measure);
            }

            return self.arm_flip(timer, true);
        }

        if self.phase != Phase::Active || self.wake.is_some() {
            return Ok(());
        }

        let enabled = self.vrr.enabled(state);
        let flip = enabled != self.enabled
            || !state.dirty.is_empty()
            || self.cursor_generation != state.cursor.generation()
            || self.cursor != Some(state.kms_cursor_rect((0, 0)));

        if !flip && !state.pending_callbacks() {
            return Ok(());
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
            && let Some(at) = self.timing.deadline(monotonic_ns())
        {
            timer.set_at(at)?;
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
            if !cursor_only {
                self.compose(state)?;
            }
        }

        self.enabled = enabled;
        timing::submit(state);

        if state.gpu_busy() {
            self.wake = Some(Wake::Fence);
            return Ok(());
        }

        self.arm_flip(timer, flip)
    }

    fn compose(&self, state: &mut State) -> io::Result<()> {
        if state.gpu.is_some() {
            // Test-only stall proves the journey still fails on compositor delays.
            if let Some(delay) = self.drag_stall
                && state.drag.is_some()
            {
                std::thread::sleep(delay);
            }

            if state.dirty.is_empty() {
                state.dirty.add(state.bounds());
            }

            state.headless_compose(&state.dma_poll.clone(), self.measure)?;
        } else {
            state.prepare_present();
            state.scan_out_fake();
            state.compose();
            state.seq += 1;
            state.trace.push(Event::Number("frame", state.seq));
        }

        Ok(())
    }

    fn arm_flip(&mut self, timer: &Timer, flip: bool) -> io::Result<()> {
        // A repaint can cross a refresh boundary before the frame is ready.
        let submitted = monotonic_ns();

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
                state.trace.push(Event::Number("kms-repaint-deadline", at));
                self.submit(state, timer, true, self.vrr.enabled(state))?;
            }
            Some(Wake::Complete { at, flip, .. }) => {
                if flip && let Some(seat) = &mut self.seat {
                    seat.presented();
                }

                self.sequence = self.sequence.wrapping_add(1);
                let event = FlipEvent {
                    page_flip: flip,
                    user_data: state.seq,
                    seconds: (at / 1_000_000_000) as u32,
                    microseconds: ((at / 1000) % 1_000_000) as u32,
                    sequence: self.sequence,
                    crtc: 1,
                };

                self.timing.observe(timing::timestamp(&event), self.enabled);
                let refresh = if self.enabled { 0 } else { self.refresh_mhz };
                state.finish_dma_release();
                timing::complete(state, &event, refresh, false);

                if self.phase.drained() {
                    note_pause(state);

                    if self
                        .controls
                        .as_ref()
                        .is_some_and(|controls| !controls.directory.join("paused").exists())
                    {
                        self.resume(state);

                        if let Some(controls) = &mut self.controls {
                            controls.reconcile(&state.dma_poll.clone(), state)?;
                        }
                    }
                }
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
