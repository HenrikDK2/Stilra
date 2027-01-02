use super::{arm_callbacks, dump};
use crate::fake_clock;
use std::io;
use wm_commit_pixels::dmabuf::lease::DmabufLeaseStateOps as _;
use wm_gpu_frame::frame_loop::GpuModState as _;
use wm_gpu_paint::callbacks::{GpuCallbacksCrateState, GpuCallbacksState};
use wm_lifecycle::pass::PassState as _;
use wm_ops_base::idle::blank::IdleBlankState as _;

pub struct Events {
    clock: Option<fake_clock::Clock>,
    timer: stilra_sys::event::Timer,
    tick: u64,
    period: u64,
    independent_clocks: bool,
    dump: Option<std::path::PathBuf>,
    requested: bool,
    /// The blocker last marked for the startup bench.
    waiting: Option<&'static str>,
    /// `WM_TEST_ANIMATION_FRAMES`: directory that receives every completed frame.
    record: Option<std::path::PathBuf>,
    record_pause: Option<std::path::PathBuf>,
    recorded: u64,
}

impl Events {
    pub fn new(
        poll: &stilra_sys::event::Poll,
        refresh: u32,
        dump: Option<std::path::PathBuf>,
        mut clock: Option<fake_clock::Clock>,
        independent_clocks: bool,
    ) -> io::Result<Self> {
        let timer = stilra_sys::event::Timer::registered(poll, 5)?;

        if let Some(clock) = &mut clock {
            clock.watch(poll)?;
        }

        Ok(Self {
            clock,
            timer,
            tick: 0,
            period: 1_000_000_000 / u64::from(refresh),
            independent_clocks,
            dump,
            requested: false,
            waiting: None,
            record: stilra_sys::test_var!("WM_TEST_ANIMATION_FRAMES").map(Into::into),
            record_pause: stilra_sys::test_var!("WM_TEST_ANIMATION_FRAMES_PAUSE").map(Into::into),
            recorded: 0,
        })
    }

    pub fn tick(&mut self, state: &mut wm_state::State, refresh: u32) -> io::Result<()> {
        if !self.timer.expired()? {
            return Ok(());
        }

        if let Some(clock) = &mut self.clock {
            return clock.tick(state, &self.timer);
        }

        state
            .trace
            .push(wm_trace_model::Event::Number("callback-tick", self.tick));
        self.tick = 0;

        if self.independent_clocks {
            let now = stilra_sys::time::monotonic_ns();

            for index in 0..state.outputs.len() {
                let output = &mut state.outputs[index];
                let deadline = output.headless_deadline_ns;

                if deadline != 0 && deadline <= now {
                    output.headless_deadline_ns = 0;
                    state.headless_tick_output(index, wm_dispatch_base::output_globals::output_id);
                }
            }
        } else {
            state.headless_tick(refresh, wm_dispatch_base::output_globals::output_id);
        }

        Ok(())
    }

    pub fn seat_events_pending(&self) -> bool {
        self.clock
            .as_ref()
            .is_some_and(fake_clock::Clock::seat_events_pending)
    }

    pub fn fake_event(
        &mut self,
        token: u64,
        poll: &stilra_sys::event::Poll,
        state: &mut wm_state::State,
    ) -> io::Result<()> {
        let clock = self
            .clock
            .as_mut()
            .expect("poll token requires fake KMS clock");
        match token {
            wm_backend_kms::devices::TOKEN => clock.seat_event(state, &self.timer),
            fake_clock::NODES => clock.nodes(poll, state, &self.timer),
            fake_clock::POINTER => clock.pointer(state),
            fake_clock::CALLBACK_VBLANK => clock.callback_vblank(state),
            _ => unreachable!(),
        }
    }

    pub fn draw(
        &mut self,
        state: &mut wm_state::State,
        poll: &stilra_sys::event::Poll,
        input: Option<&mut wayland_server::Display<wm_state::State>>,
    ) -> io::Result<()> {
        state.discard_blanked_damage();

        if let Some(clock) = &mut self.clock {
            clock.draw(state, &self.timer, input)?;
        } else {
            if input.is_some() && !state.gpu_busy() {
                state.flush_before_compose(input)?;
            }
            // Snapshot the tracks belonging to this submission. Dispatches before
            // fence completion can retarget them or finish them entirely.
            let profile = stilra_trace::profile::enabled() && !state.gpu_busy();
            stilra_trace::profile::phase("compose-start");
            state.headless_compose(poll)?;
            stilra_trace::profile::phase("compose-end");
            if profile && state.gpu_busy() {
                let motion = &state.render.anim;
                let retiles = motion
                    .running_tracks()
                    .filter(|(_, kind)| *kind == "retile")
                    .count();
                stilra_trace::profile::instant!(
                    "headless-motion",
                    [
                        state.clock.seq + 1,
                        retiles as u64,
                        u64::from(motion.active()),
                        0
                    ]
                );
            }
            self.arm(state)?;
        }

        Ok(())
    }

    fn arm(&mut self, state: &mut wm_state::State) -> io::Result<()> {
        if self.independent_clocks {
            return self.arm_outputs(state);
        }

        arm_callbacks(
            &self.timer,
            &mut self.tick,
            self.period,
            state.needs_headless_tick(),
        )
    }

    fn arm_outputs(&mut self, state: &mut wm_state::State) -> io::Result<()> {
        use wm_state::output_bit;

        let pending = state.pending_headless_outputs();
        let mut now = None;
        let mut earliest = None;

        for output in &mut state.outputs {
            if pending & output_bit(output.id) == 0 {
                output.headless_deadline_ns = 0;
                continue;
            }

            if output.headless_deadline_ns == 0 {
                let stamp = *now.get_or_insert_with(stilra_sys::time::monotonic_ns);
                let period = output.refresh_period_ns();
                output.headless_deadline_ns = stamp + period - stamp % period;
            }

            let deadline = output.headless_deadline_ns;
            earliest = Some(earliest.map_or(deadline, |other: u64| other.min(deadline)));
        }

        let next = earliest.unwrap_or(0);

        if next != self.tick {
            self.timer.set_at(next)?;
            self.tick = next;

            if next != 0 {
                stilra_trace::profile::instant!("repaint-scheduled", [next, 0, 0, 0]);
            }
        }

        Ok(())
    }

    pub fn request_dump(&mut self) {
        self.requested = self.dump.is_some();
    }

    /// What keeps a requested dump from being written yet (the name of its startup mark).
    fn blocker(&self, state: &wm_state::State) -> Option<&'static str> {
        let frame_pending = self
            .clock
            .as_ref()
            .is_some_and(fake_clock::Clock::frame_pending);

        Some(if state.render.anim.active() {
            "dump-wait:animation"
        } else if state.render.night.fading() || state.white_ease_active() {
            "dump-wait:ease"
        } else if state.session.idle.veil.fading() {
            "dump-wait:veil"
        } else if state.gpu_busy() || state.lease_import_pending() {
            "dump-wait:gpu"
        } else if frame_pending {
            "dump-wait:frame"
        } else if state.render.gpu.is_some() && !state.dirty.is_empty() {
            "dump-wait:dirty"
        } else {
            return None;
        })
    }

    /// Writes a requested dump once the frame is complete and animations rest.
    pub fn finish_dump(&mut self, state: &mut wm_state::State) -> io::Result<()> {
        if let Some(directory) = &self.record
            && state.clock.seq != self.recorded
        {
            self.recorded = state.clock.seq;

            if !self.record_pause.as_ref().is_some_and(|path| path.exists()) {
                save(
                    &directory.join(format!("{:05}.ppm", state.clock.seq)),
                    state,
                );
            }
        }

        if self.requested {
            let blocker = self.blocker(state);

            if blocker != self.waiting {
                self.waiting = blocker;
                stilra_trace::profile::phase(blocker.unwrap_or("dump-wait:none"));
            }

            if blocker.is_none() {
                if let Some(path) = &self.dump {
                    save(path, state);
                    stilra_trace::profile::phase("dump-written");
                }

                self.requested = false;
            }
        }

        Ok(())
    }
}

/// A failed frame dump (for example, a full disk) loses that frame only.
/// The session keeps running and later dumps retry.
fn save(path: &std::path::Path, state: &mut wm_state::State) {
    if let Err(error) = dump(path, state) {
        if let Err(error) = std::fs::remove_file(path.with_added_extension("tmp"))
            && error.kind() != io::ErrorKind::NotFound
        {
            stilra_log::warn!("output", "remove a partial frame dump: {error}");
        }
        stilra_log::warn!("output", "frame dump {} failed: {error}", path.display());
    }
}
