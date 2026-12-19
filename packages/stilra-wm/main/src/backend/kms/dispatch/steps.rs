//! Named steps of the KMS event dispatch: DRM events, the repaint wake and input devices.

use super::{chord, noop::is_noop, profile_input};
use crate::backend::kms::{Session, key_state::Record, plan::Result};
use crate::{state::State, trace::Event};
use std::io;
use stilra_sys_display::{drm::FlipEvent, evdev};
use wayland_server::protocol::wl_pointer::{Axis, ButtonState};
use wm_core::trace::InputId;

impl Session<'_> {
    pub(super) fn drm_events(&mut self, state: &mut State) -> Result<()> {
        for event in self.plan.card.read_events(&mut [0; 4096])? {
            let event = event?;

            if self.vblank.complete(&event) {
                self.timing
                    .observe_callback(super::super::timing::timestamp(&event));
                super::super::timing::complete_callback_vblank(state, &event);
            } else if self.pending == Some(event.user_data) {
                self.flip_completed(&event, state);
            }
        }

        Ok(())
    }

    fn flip_completed(&mut self, event: &FlipEvent, state: &mut State) {
        // A flip event we queued retires buffers and paces the next frame: it is work, so the
        // wakeup `no_work` count (dispatches that reported none) must not include it.
        stilra_sys::event::note_work();
        super::super::timing::note_flip_event(event);
        self.pending = None;
        state.finish_dma_release();

        // The fence signals before the flip it gates, so its time is known here.
        if let Some(signalled) = state.gpu_signalled(&state.dma_poll.clone()) {
            self.timing
                .gpu_done_after(signalled, state.gpu_client_wait());
        }

        let cursor_only = self.cursor_flip.take() == Some(event.user_data);

        if event.page_flip {
            self.first_presented = true;
            self.displayed = state.presented.clone();

            // A cursor-plane commit queued nothing for the scanout to retire.
            if !cursor_only {
                self.scanout_flipped(state);
            }
        }

        let asynchronous = event.page_flip && self.flip_mode == super::super::FlipMode::Async;

        let refresh = if self.enabled {
            0
        } else {
            self.plan.refresh_mhz()
        };

        if event.page_flip {
            self.timing
                .flip_landed(super::super::timing::timestamp(event));
        }

        if asynchronous {
            self.timing.clear_anchor();
        } else {
            self.timing
                .observe(super::super::timing::timestamp(event), self.enabled);
        }
        super::super::timing::complete(state, event, refresh, asynchronous);
        complete_kms_staging(
            state,
            !state.dirty.is_empty() || self.due || self.deadline.is_some(),
        );
    }

    /// The repaint timer fired. The wakeup counter counts every fire of the timer fd; the
    /// `frame-repaint-wake` span exists only when a deadline was still armed. A fire whose
    /// deadline was cancelled or reset meanwhile (`cancel_repaint`, a session reset) counts as
    /// a wakeup with no span and no work, so wakeups >= spans by exactly those stale fires.
    pub(super) fn repaint_wake(&mut self, state: &mut State) -> Result<()> {
        self.timer.consume()?;

        if let Some(deadline) = self.deadline.take() {
            self.due = true;
            // This wake starts the frame's composition: the flip event paced it,
            // the deadline lets later commits and pointer motion into the frame.
            stilra_sys::event::note_work();
            self.timing.wake(deadline);
            self.timing.woke(stilra_sys::time::monotonic_ns());
            super::super::frame_trace::wake(state.seq.wrapping_add(1), deadline, || {
                self.timing.next_vblank(deadline)
            });
            state
                .trace
                .push(Event::Number("kms-repaint-deadline", deadline));
        }

        Ok(())
    }

    pub(super) fn read_input(&mut self, slot: usize, state: &mut State) -> Result<()> {
        let mut batch = [evdev::InputEvent::default(); 32];
        // opt-switch: owner=lead since=2026-12-17
        let short_read = stilra_sys::opt!("evdev-short-read");

        loop {
            let Some(d) = self.inputs.get_mut(slot).and_then(Option::as_mut) else {
                return Ok(());
            };

            let count = match d.device.read_events(&mut batch) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Ok(n) if n > 0 => n,
                result => {
                    let level = if result.as_ref().is_err_and(evdev::Device::disconnected) {
                        stilra_log::Level::Info
                    } else {
                        stilra_log::Level::Warn
                    };
                    stilra_log::event!(level, "kms", "input disconnected: {result:?}");
                    self.remove_input(slot, state);

                    return Ok(());
                }
            };

            // A read that did not fill the buffer drained the queue: the level-triggered
            // poll wakes again for later events, so the read that would only fail is spared.
            let drained = short_read && count < batch.len();

            if drained {
                stilra_sys::opt_active!("evdev-short-read");
            }

            // Idle devices report SYN-only or zero-delta batches; they change nothing.
            if !d.keys.dropped() && is_noop(&batch[..count]) {
                if drained {
                    return Ok(());
                }

                continue;
            }

            // The batch is delivered; pointer motion applies in a later coalesced frame.
            stilra_sys::event::note_work();

            let device = self.inputs[slot].as_ref().unwrap();
            let routed = device.routed.is_some();

            if device.routed.as_ref().is_some_and(|route| !route.keyboard) {
                if stilra_trace::profile::enabled() {
                    for event in &batch[..count] {
                        profile_input(&device.device, event, slot, state.trace.next_input_id());
                    }
                }

                self.route_records(slot, &batch[..count], state);

                if drained {
                    return Ok(());
                }

                continue;
            }

            // PERF: read monotonic_ns() once per evdev batch instead of per event.
            let time = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;
            let profiling = stilra_trace::profile::enabled();
            let mut rel = RelAccumulator::default();
            let mut routed_start: Option<usize> = None;

            for idx in 0..count {
                let event = &batch[idx];
                let dropped = self.inputs[slot].as_ref().unwrap().keys.dropped();

                // PERF: batch contiguous non-keyboard pointer records on combo
                // keyboard+mouse devices into a single `route_records` call.
                if routed && !dropped && is_routed_pointer_event(event) {
                    if profiling {
                        let id = state.trace.next_input_id();
                        profile_input(&self.inputs[slot].as_ref().unwrap().device, event, slot, id);
                    }
                    routed_start.get_or_insert(idx);
                    continue;
                }

                if let Some(start) = routed_start.take() {
                    self.route_records(slot, &batch[start..idx], state);
                }

                if self.input_event(slot, event, (routed, time), &mut rel, state)? {
                    return Ok(());
                }
            }

            if let Some(start) = routed_start.take() {
                self.route_records(slot, &batch[start..count], state);
            }
            rel.flush(time, state);

            if drained {
                return Ok(());
            }
        }
    }

    /// One evdev event; `true` when dispatch must stop (the exit chord).
    fn input_event(
        &mut self,
        slot: usize,
        event: &evdev::InputEvent,
        (routed, time): (bool, u32),
        rel: &mut RelAccumulator,
        state: &mut State,
    ) -> Result<bool> {
        let id = state.trace.next_input_id();
        let profiling = stilra_trace::profile::enabled();
        if profiling {
            profile_input(&self.inputs[slot].as_ref().unwrap().device, event, slot, id);
        }
        let device = self.inputs[slot].as_mut().unwrap();

        match device.keys.record(event) {
            Record::Ignore => return Ok(false),
            Record::Dispatch => {}
            Record::Resync => {
                rel.flush(time, state);
                if let Some(enabled) = device.device.num_lock_led().ok().flatten() {
                    state.set_num_lock(enabled);
                }

                self.release_pressed(slot, state);

                if let Some(route) = self.inputs[slot]
                    .as_mut()
                    .and_then(|device| device.routed.as_mut())
                {
                    route.register(state);
                }
                return Ok(false);
            }
        }

        if routed && is_routed_pointer_event(event) {
            self.route_records(slot, std::slice::from_ref(event), state);
            return Ok(false);
        }

        let source = if profiling {
            device.device.event_timestamp_ns(event)
        } else {
            None
        };
        match (event.kind, event.code) {
            // PERF: coalesce REL_X/REL_Y within an EV_SYN frame into one relative move.
            (2, 0) => rel.add_x(f64::from(event.value), source),
            (2, 1) => rel.add_y(f64::from(event.value), source),
            (0, 0) => rel.flush(time, state),
            // EV_LED / LED_NUML reports the kernel's effective indicator.
            (0x11, 0) if device.typing_keyboard => state.set_num_lock(event.value != 0),
            (1, code) if device.keys.transition(event, &mut self.held) => {
                // Flush any accumulated pointer motion before key/button delivery.
                rel.flush(time, state);
                return self.key_press(slot, event, (id, time, source), code, state);
            }
            (2, code @ (6 | 8)) => {
                rel.flush(time, state);
                state.flush_hover_focus();
                state.note_input();
                state.flush_motion();

                for p in state.pointer_targets() {
                    p.axis(
                        time,
                        if code == 8 {
                            Axis::VerticalScroll
                        } else {
                            Axis::HorizontalScroll
                        },
                        f64::from(event.value) * if code == 8 { -10.0 } else { 10.0 },
                    );

                    state.finish_pointer_frame(p);
                }
            }
            _ => {}
        }

        Ok(false)
    }

    /// A keyboard or button press; `true` when dispatch must stop (the exit chord).
    fn key_press(
        &mut self,
        slot: usize,
        event: &evdev::InputEvent,
        (id, time, source): (InputId, u32, Option<u64>),
        code: u16,
        state: &mut State,
    ) -> Result<bool> {
        let down = event.value == 1;
        let device = self.inputs[slot].as_mut().unwrap();
        let i = usize::from(code);
        if device.typing_keyboard && down && code < 256 {
            state
                .seat
                .devices
                .typing(super::super::routed::event_time_us(event));
        }
        if (272..=279).contains(&code) {
            state.pointer_button_from_device(
                time,
                code.into(),
                if down {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                },
                source,
            );
            return Ok(false);
        }

        let num_lock = (code == 69 && down).then(|| {
            let enabled = !state.share.shortcuts.num_lock_led.unwrap_or(false);
            let led = device.device.set_num_lock_led(enabled);
            led.ok().flatten().unwrap_or(enabled)
        });

        let held = |left: usize, right: usize| self.held[left] != 0 || self.held[right] != 0;

        let ctrl_alt = held(29, 97) && held(56, 100);

        let binding = if state.seat.binding_mod == wm_core::keymap::ALT {
            held(56, 100)
        } else {
            held(125, 126)
        };

        let shift = binding && held(42, 54);

        if chord::exit_chord(state.session_lock.locked(), down, code, ctrl_alt, shift) {
            state.trace.push(Event::Key(id, true));
            state.trace.push(Event::Action("exit"));
            state.exit = true;
            return Ok(true);
        }

        if self.vt_key(code, (down, ctrl_alt), id, state) {
            return Ok(false);
        }

        if down || state.seat.pressed[i] {
            state.key_from_device((time, code.into(), down), id, source, num_lock);
        }

        Ok(false)
    }
}

mod vt;

fn complete_kms_staging(state: &mut State, frame_follows: bool) {
    if let Some(gpu) = &mut state.render.gpu
        && let Err(error) = gpu.core.staging_completed(&state.dma_poll, frame_follows)
    {
        stilra_log::warn!("kms", "gpu staging idle timer: {error}");
    }
}

#[inline]
fn is_routed_pointer_event(event: &evdev::InputEvent) -> bool {
    matches!(
        (event.kind, event.code),
        (0, 0) | (2 | 3, _) | (1, 272..=279)
    )
}

/// Accumulates `REL_X`/`REL_Y` events within an `EV_SYN` frame so diagonal
/// pointer packets dispatch as a single relative motion instead of two.
#[derive(Default)]
struct RelAccumulator {
    dx: f64,
    dy: f64,
    source: Option<u64>,
}

impl RelAccumulator {
    #[inline]
    fn add_x(&mut self, dx: f64, source: Option<u64>) {
        self.dx += dx;
        if source.is_some() {
            self.source = source;
        }
    }

    #[inline]
    fn add_y(&mut self, dy: f64, source: Option<u64>) {
        self.dy += dy;
        if source.is_some() {
            self.source = source;
        }
    }

    #[inline]
    fn take(&mut self) -> Option<((f64, f64), Option<u64>)> {
        if self.dx == 0.0 && self.dy == 0.0 {
            self.source = None;
            return None;
        }
        let delta = (self.dx, self.dy);
        self.dx = 0.0;
        self.dy = 0.0;
        Some((delta, self.source.take()))
    }

    #[inline]
    fn flush(&mut self, time: u32, state: &mut State) {
        if let Some((delta, source)) = self.take() {
            state.pointer_relative(time, delta, delta, source);
        }
    }
}

#[cfg(feature = "unit-tests")]
#[path = "steps_tests.rs"]
mod tests;
