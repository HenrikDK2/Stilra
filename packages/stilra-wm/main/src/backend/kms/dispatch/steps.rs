//! Named steps of the KMS event dispatch: DRM events, the repaint wake and input devices.

use super::{chord, noop::is_noop, profile_input};
use crate::backend::kms::{Session, key_state::Record, plan::Result};
use crate::{state::State, trace::Event};
use std::io;
use stilra_sys_display::{drm::FlipEvent, evdev};
use wayland_server::protocol::wl_pointer::{Axis, ButtonState};
use wm_core::trace::InputId;

impl Session<'_> {
    pub(super) fn drm_events(&mut self, s: &mut State) -> Result<()> {
        for e in self.plan.card.read_events(&mut [0; 4096])? {
            let e = e?;

            if self.vblank.complete(&e) {
                self.timing
                    .observe_callback(super::super::timing::timestamp(&e));
                super::super::timing::complete_callback_vblank(s, &e);
            } else if self.pending == Some(e.user_data) {
                self.flip_completed(&e, s);
            }
        }

        Ok(())
    }

    fn flip_completed(&mut self, e: &FlipEvent, s: &mut State) {
        super::super::timing::note_flip_event(e);
        self.pending = None;
        s.finish_dma_release();

        // The fence signals before the flip it gates, so its time is known here.
        if let Some(signalled) = s.gpu_signalled(&s.dma_poll.clone()) {
            self.timing.gpu_done(signalled);
        }

        let cursor_only = self.cursor_flip.take() == Some(e.user_data);

        if e.page_flip {
            self.first_presented = true;
            self.displayed = s.presented.clone();

            // A cursor-plane commit queued nothing for the scanout to retire.
            if !cursor_only {
                self.scanout_flipped(s);
            }
        }

        let asynchronous = e.page_flip && self.flip_mode == super::super::FlipMode::Async;

        let refresh = if self.enabled {
            0
        } else {
            self.plan.refresh_mhz()
        };

        if e.page_flip {
            self.timing.flip_landed(super::super::timing::timestamp(e));
        }

        self.timing.observe(
            super::super::timing::timestamp(e),
            self.enabled || asynchronous,
        );
        super::super::timing::complete(s, e, refresh, asynchronous);
    }

    pub(super) fn repaint_wake(&mut self, s: &mut State) -> Result<()> {
        self.timer.consume()?;

        if let Some(deadline) = self.deadline.take() {
            self.due = true;
            // This wake starts the frame's composition: the flip event paced it,
            // the deadline lets later commits and pointer motion into the frame.
            stilra_sys::event::note_work();
            self.timing.wake(deadline);
            self.timing.woke(stilra_sys::time::monotonic_ns());
            super::super::frame_trace::wake(s.seq.wrapping_add(1), deadline, || {
                self.timing.next_vblank(deadline)
            });
            s.trace
                .push(Event::Number("kms-repaint-deadline", deadline));
        }

        Ok(())
    }

    pub(super) fn read_input(&mut self, slot: usize, s: &mut State) -> Result<()> {
        let mut batch = [evdev::InputEvent::default(); 32];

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
                    self.remove_input(slot, s);

                    return Ok(());
                }
            };

            // Idle devices report SYN-only or zero-delta batches; they change nothing.
            if !d.keys.dropped() && is_noop(&batch[..count]) {
                continue;
            }

            let device = self.inputs[slot].as_ref().unwrap();
            let routed = device.routed.is_some();

            if device.routed.as_ref().is_some_and(|route| !route.keyboard) {
                if stilra_trace::profile::enabled() {
                    for event in &batch[..count] {
                        profile_input(&device.device, event, slot, s.trace.next_input_id());
                    }
                }

                self.route_records(slot, &batch[..count], s);
                continue;
            }
            for e in &batch[..count] {
                if self.input_event(slot, e, routed, s)? {
                    return Ok(());
                }
            }
        }
    }

    /// One evdev event; `true` when dispatch must stop (the exit chord).
    fn input_event(
        &mut self,
        slot: usize,
        e: &evdev::InputEvent,
        routed: bool,
        s: &mut State,
    ) -> Result<bool> {
        let id = s.trace.next_input_id();
        profile_input(&self.inputs[slot].as_ref().unwrap().device, e, slot, id);
        let time = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;
        let device = self.inputs[slot].as_mut().unwrap();

        match device.keys.record(e) {
            Record::Ignore => return Ok(false),
            Record::Dispatch => {}
            Record::Resync => {
                if let Some(enabled) = device.device.num_lock_led().ok().flatten() {
                    s.set_num_lock(enabled);
                }

                self.release_pressed(slot, s);

                if let Some(route) = self.inputs[slot]
                    .as_mut()
                    .and_then(|device| device.routed.as_mut())
                {
                    route.register(s);
                }
                return Ok(false);
            }
        }

        if routed && matches!((e.kind, e.code), (0, 0) | (2 | 3, _) | (1, 272..=279)) {
            self.route_records(slot, std::slice::from_ref(e), s);
            return Ok(false);
        }

        let source = if stilra_trace::profile::enabled() {
            device.device.event_timestamp_ns(e)
        } else {
            None
        };
        match (e.kind, e.code) {
            // EV_LED / LED_NUML reports the kernel's effective indicator.
            (0x11, 0) if device.typing_keyboard => s.set_num_lock(e.value != 0),
            (1, code) if device.keys.transition(e, &mut self.held) => {
                return self.key_press(slot, e, (id, time, source), code, s);
            }
            (2, code @ 0..=1) => {
                let delta = f64::from(e.value);

                // Deltas are logical; the pointer stays on the outputs.
                let delta = if code == 0 { (delta, 0.) } else { (0., delta) };
                s.pointer_relative(time, delta, delta, source);
            }
            (2, code @ (6 | 8)) => {
                s.note_input();
                s.flush_motion();

                for p in s.pointer_targets() {
                    p.axis(
                        time,
                        if code == 8 {
                            Axis::VerticalScroll
                        } else {
                            Axis::HorizontalScroll
                        },
                        f64::from(e.value) * if code == 8 { -10.0 } else { 10.0 },
                    );

                    s.finish_pointer_frame(p);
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
        e: &evdev::InputEvent,
        (id, time, source): (InputId, u32, Option<u64>),
        code: u16,
        s: &mut State,
    ) -> Result<bool> {
        let down = e.value == 1;
        let device = self.inputs[slot].as_mut().unwrap();
        let i = usize::from(code);
        if device.typing_keyboard && down && code < 256 {
            let at = e.seconds * 1_000_000 + e.microseconds;
            s.seat.devices.typing(at as u64);
        }
        if (272..=279).contains(&code) {
            s.pointer_button_from_device(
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
            let enabled = !s.share.shortcuts.num_lock_led.unwrap_or(false);
            let led = device.device.set_num_lock_led(enabled);
            led.ok().flatten().unwrap_or(enabled)
        });

        let held = |left: usize, right: usize| self.held[left] != 0 || self.held[right] != 0;

        let ctrl_alt = held(29, 97) && held(56, 100);

        let binding = if s.seat.binding_mod == wm_core::keymap::ALT {
            held(56, 100)
        } else {
            held(125, 126)
        };

        let shift = binding && held(42, 54);

        if chord::exit_chord(s.session_lock.locked(), down, code, ctrl_alt, shift) {
            s.trace.push(Event::Key(id, true));
            s.trace.push(Event::Action("exit"));
            s.exit = true;
            return Ok(true);
        }

        if self.vt_key(code, (down, ctrl_alt), id, s) {
            return Ok(false);
        }

        if down || s.seat.pressed[i] {
            s.key_from_device((time, code.into(), down), id, source, num_lock);
        }

        Ok(false)
    }

    /// A Ctrl+Alt+Fn VT switch key; `true` when the key was consumed.
    fn vt_key(
        &mut self,
        code: u16,
        (down, ctrl_alt): (bool, bool),
        id: InputId,
        s: &mut State,
    ) -> bool {
        if !matches!(code, 59..=68 | 87..=88) {
            return false;
        }

        let vt = if code <= 68 { code - 58 } else { code - 76 };
        let bit = 1 << (vt - 1);

        if down && ctrl_alt {
            s.trace.push(Event::Key(id, true));
            self.vt_keys |= bit;
            stilra_log::info!("logind", vt = vt, "switch VT");
            let result = self.devices.borrow_mut().seat.switch_vt(vt.into());

            if let Err(error) = result {
                stilra_log::warn!("logind", vt = vt, "VT failed: {error}");
            }

            return true;
        }

        if !down && self.vt_keys & bit != 0 {
            s.trace.push(Event::Key(id, false));
            self.vt_keys &= !bit;
            return true;
        }

        false
    }
}
