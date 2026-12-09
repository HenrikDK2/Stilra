use super::{Session, plan::Result};
use crate::{state::State, trace::Event};
use std::io;
use wayland_server::{
    Resource,
    protocol::wl_pointer::{Axis, ButtonState},
};

use stilra_sys::evdev;

mod chord;
mod noop;
use noop::is_noop;

#[inline]
fn profile_input(device: &evdev::Device, event: &evdev::InputEvent, slot: usize) {
    stilra_trace::profile::instant!(
        "evdev-input",
        [
            device.event_timestamp_ns(event).unwrap_or(0),
            u64::from(event.kind),
            u64::from(event.code),
            slot as u64,
        ]
    );
}

impl Session<'_> {
    #[expect(
        clippy::too_many_lines,
        reason = "quality backlog: extract named steps"
    )]
    #[expect(
        clippy::excessive_nesting,
        reason = "quality backlog: flatten nested branches"
    )]
    #[expect(
        clippy::cognitive_complexity,
        reason = "quality backlog: simplify branches"
    )]
    pub fn dispatch(&mut self, token: u64, s: &mut State) -> Result<()> {
        if token == 6 {
            for e in self.plan.card.read_events(&mut [0; 4096])? {
                let e = e?;

                if !e.page_flip && self.callback_vblank == Some(e.user_data) {
                    self.callback_vblank = None;
                    self.timing.observe_callback(super::timing::timestamp(&e));
                    super::timing::complete_callback_vblank(s, &e);
                } else if self.pending == Some(e.user_data) {
                    super::timing::note_flip_event(&e);
                    self.pending = None;
                    s.finish_dma_release();

                    // The fence signals before the flip it gates, so its time is known here.
                    if let Some(signalled) = s.gpu_signalled() {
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

                    let asynchronous = e.page_flip && self.flip_mode == super::FlipMode::Async;

                    let refresh = if self.enabled {
                        0
                    } else {
                        self.plan.refresh_mhz()
                    };

                    if e.page_flip {
                        self.timing.flip_landed(super::timing::timestamp(&e));
                    }

                    self.timing
                        .observe(super::timing::timestamp(&e), self.enabled || asynchronous);
                    super::timing::complete(s, &e, refresh, asynchronous);
                }
            }

            return Ok(());
        }

        if token == 7 {
            self.timer.consume()?;

            if let Some(deadline) = self.deadline.take() {
                self.due = true;
                self.timing.wake(deadline);
                self.timing.woke(stilra_sys::time::monotonic_ns());
                super::frame_trace::wake(s.seq.wrapping_add(1), deadline, || {
                    self.timing.next_vblank(deadline)
                });
                s.trace
                    .push(Event::Number("kms-repaint-deadline", deadline));
            }

            return Ok(());
        }

        if token == super::hotplug::TOKEN {
            return self.input_nodes_changed(s);
        }

        let Some(slot) = token
            .checked_sub(super::INPUT_TOKEN_BASE)
            .map(|slot| slot as usize)
        else {
            return Ok(());
        };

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
            if is_noop(&batch[..count]) {
                continue;
            }

            let device = self.inputs[slot].as_ref().unwrap();
            let routed = device.routed.is_some();

            if device.routed.as_ref().is_some_and(|route| !route.keyboard) {
                if stilra_trace::profile::enabled() {
                    for event in &batch[..count] {
                        profile_input(&device.device, event, slot);
                    }
                }

                self.route_records(slot, &batch[..count], s);
                continue;
            }

            for e in &batch[..count] {
                profile_input(&self.inputs[slot].as_ref().unwrap().device, e, slot);
                let time = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;
                let down = e.value == 1;
                let device = self.inputs[slot].as_mut().unwrap();

                if device.typing_keyboard && e.kind == 1 && down && e.code < 256 {
                    let at = e.seconds * 1_000_000 + e.microseconds;
                    s.devices.typing(at as u64);
                }

                if device.dropped {
                    if (e.kind, e.code) == (0, 0) {
                        device.dropped = false;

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
                    }

                    continue;
                }

                if routed && matches!((e.kind, e.code), (0, 0) | (2, _) | (1, 272..=279)) {
                    self.route_records(slot, std::slice::from_ref(e), s);
                    continue;
                }

                match (e.kind, e.code) {
                    (0, 3) => device.dropped = true,
                    // EV_LED / LED_NUML reports the kernel's effective indicator.
                    (0x11, 0) if device.typing_keyboard => s.set_num_lock(e.value != 0),
                    (1, code) if matches!(code, 0..=255 | 272..=279) && (down || e.value == 0) => {
                        let i = usize::from(code);
                        let pressed = &mut device.pressed[i];

                        if std::mem::replace(pressed, down) == down {
                            continue;
                        }

                        let count = &mut self.held[i];

                        if down {
                            *count += 1
                        } else {
                            *count -= 1
                        }

                        if *count != u32::from(down) {
                            continue;
                        }

                        if code >= 272 {
                            s.pointer_button(
                                time,
                                code.into(),
                                if down {
                                    ButtonState::Pressed
                                } else {
                                    ButtonState::Released
                                },
                            );
                            continue;
                        }

                        if code == 69 && down {
                            let enabled = !s.share.shortcuts.num_lock_led.unwrap_or(false);

                            match device.device.set_num_lock_led(enabled).ok().flatten() {
                                Some(enabled) => s.set_num_lock(enabled),
                                None => s.set_num_lock(enabled),
                            }
                        }

                        let held = |left: usize, right: usize| {
                            self.held[left] != 0 || self.held[right] != 0
                        };

                        let ctrl_alt = held(29, 97) && held(56, 100);

                        let binding = if s.binding_mod == wm_core::keymap::ALT {
                            held(56, 100)
                        } else {
                            held(125, 126)
                        };

                        let shift = binding && held(42, 54);

                        if chord::exit_chord(s.session_lock.locked(), down, code, ctrl_alt, shift) {
                            s.trace.push(Event::Key(code.into(), true));
                            s.trace.push(Event::Action("exit"));
                            s.exit = true;
                            return Ok(());
                        }

                        if matches!(code,59..=68|87..=88) {
                            let vt = if code <= 68 { code - 58 } else { code - 76 };
                            let bit = 1 << (vt - 1);

                            if down && ctrl_alt {
                                s.trace.push(Event::Key(code.into(), true));
                                self.vt_keys |= bit;
                                stilra_log::info!("logind", vt = vt, "switch VT");
                                let result = self.devices.borrow_mut().seat.switch_vt(vt.into());

                                if let Err(error) = result {
                                    stilra_log::warn!("logind", vt = vt, "VT failed: {error}");
                                }

                                continue;
                            }

                            if !down && self.vt_keys & bit != 0 {
                                s.trace.push(Event::Key(code.into(), false));
                                self.vt_keys &= !bit;
                                continue;
                            }
                        }

                        if down || s.pressed[i] {
                            let source = if stilra_trace::profile::enabled() {
                                device.device.event_timestamp_ns(e)
                            } else {
                                None
                            };
                            s.key_from_device(time, code.into(), down, source);
                        }
                    }
                    (2, code @ 0..=1) => {
                        let delta = f64::from(e.value);

                        // Deltas are logical; the pointer stays on the outputs.
                        let delta = if code == 0 { (delta, 0.) } else { (0., delta) };
                        s.pointer_relative(time, delta, delta);
                    }
                    (2, code @ (6 | 8)) => {
                        s.note_input();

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

                            if p.version() >= 5 {
                                p.frame()
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    pub(super) fn release_pressed(&mut self, slot: usize, s: &mut State) {
        self.forget_routed(slot, s);

        let time = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;

        for (code, down) in self.inputs[slot]
            .as_mut()
            .unwrap()
            .pressed
            .iter_mut()
            .enumerate()
        {
            if !std::mem::take(down) {
                continue;
            }

            self.held[code] -= 1;

            if self.held[code] != 0 {
                continue;
            }

            match code {
                272..=279 => s.pointer_button(time, code as u32, ButtonState::Released),
                59..=68 => {
                    self.vt_keys &= !(1 << (code - 59));

                    if s.pressed[code] {
                        s.key(time, code as u32, false);
                    }
                }
                87..=88 => {
                    self.vt_keys &= !(1 << (code - 77));

                    if s.pressed[code] {
                        s.key(time, code as u32, false);
                    }
                }
                _ if s.pressed[code] => s.key(time, code as u32, false),
                _ => {}
            }
        }
    }
}
