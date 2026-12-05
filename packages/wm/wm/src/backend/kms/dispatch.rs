use super::{Session, plan::Result};
use crate::{state::State, trace::Event};
use std::io;
use wayland_server::{
    Resource,
    protocol::wl_pointer::{Axis, ButtonState},
};

use stilra_sys::evdev;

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

                if self.pending == Some(e.user_data) {
                    self.pending = None;
                    s.finish_dma_release();

                    let ns =
                        u64::from(e.seconds) * 1_000_000_000 + u64::from(e.microseconds) * 1000;
                    if e.page_flip {
                        self.displayed = s.presented.clone();
                        self.scanout_flipped(s);
                        s.trace.push(Event::Number("present", e.user_data));
                        s.trace.push(Event::Number("present_kernel_ns", ns));
                    }

                    let frame = crate::handlers::presentation::Frame::kms(
                        ns,
                        e.sequence,
                        &mut s.presentation_seq,
                        if self.enabled {
                            0
                        } else {
                            self.plan.refresh_mhz()
                        },
                        e.page_flip,
                        e.page_flip && self.flip_mode == super::FlipMode::Async,
                    );

                    for f in &mut s.surfaces {
                        frame.complete(f, &s.wl_outputs, &mut s.trace);
                        let n = std::mem::take(&mut f.submitted_callbacks);
                        f.committed_callbacks -= n;

                        for cb in f.callbacks.drain(..n) {
                            cb.done((ns / 1_000_000) as u32)
                        }
                    }

                    if self.releasing {
                        self.finish_release()?
                    } else if self.enabled {
                        let interval = 1_000_000_000 / u64::from(self.plan.floor);
                        self.timer.set(
                            (ns + interval.saturating_sub(1_000_000))
                                .saturating_sub(stilra_sys::time::monotonic_ns())
                                .clamp(1, interval),
                        )?
                    }
                }
            }

            return Ok(());
        }

        if token == 7 {
            self.timer.consume()?;
            self.due = true;
            return Ok(());
        }

        let slot = (token - 16) as usize;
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
                    eprintln!("input disconnected: {result:?}");
                    self.release_pressed(slot, s);
                    self.inputs[slot] = None;

                    if !self
                        .inputs
                        .iter()
                        .flatten()
                        .any(|device| device.is_keyboard)
                    {
                        eprintln!("last keyboard disconnected; ending KMS session");
                        s.exit = true;
                    }

                    return Ok(());
                }
            };

            let device = self.inputs[slot].as_ref().unwrap();
            let routed = device.routed.is_some();

            if device.routed.as_ref().is_some_and(|route| !route.keyboard) {
                self.route_records(slot, &batch[..count], s);
                continue;
            }

            for e in &batch[..count] {
                let time = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;
                let down = e.value == 1;
                let device = self.inputs[slot].as_mut().unwrap();

                if e.kind == 1 && down && e.code < 256 {
                    let at = e.seconds * 1_000_000 + e.microseconds;
                    s.devices.typing(at as u64);
                }

                if device.dropped {
                    if (e.kind, e.code) == (0, 0) {
                        device.dropped = false;

                        if let Some(enabled) = device
                            .device
                            .num_lock_led()
                            .ok()
                            .flatten()
                            .or_else(|| self.tty.num_lock_led().ok())
                        {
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
                    (0x11, 0) if device.is_keyboard => s.set_num_lock(e.value != 0),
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
                                None => match self.tty.set_num_lock(enabled) {
                                    Ok(enabled) => s.set_num_lock(enabled),
                                    Err(error) => eprintln!("Num Lock LED: {error}"),
                                },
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

                        if down
                            && ((ctrl_alt && code == 14) || (code == 18 && binding && held(42, 54)))
                        {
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
                                self.tty.switch(vt)?;
                                continue;
                            }

                            if !down && self.vt_keys & bit != 0 {
                                s.trace.push(Event::Key(code.into(), false));
                                self.vt_keys &= !bit;
                                continue;
                            }
                        }

                        if down || s.pressed[i] {
                            s.key(time, code.into(), down)
                        }
                    }
                    (2, code @ 0..=1) => {
                        let delta = f64::from(e.value);

                        // Deltas are logical; the pointer stays on the outputs.
                        let delta = if code == 0 { (delta, 0.) } else { (0., delta) };
                        self.cursor_moved = true;
                        s.pointer_relative(time, delta, delta);
                        // Pointer constraints may hold or clamp the position.
                        self.cursor.x = s.host.position.0 as i32;
                        self.cursor.y = s.host.position.1 as i32;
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
