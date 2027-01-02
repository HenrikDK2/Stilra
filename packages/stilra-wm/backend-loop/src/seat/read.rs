//! Named steps of the KMS event dispatch: DRM events, the repaint wake and input devices.
use crate::SeatHost;
use wm_state::State;

use wm_compose::pointer_follow::PointerFollowState as _;
use wm_idle::evaluate::IdleEvaluateState as _;
use wm_input_base::input::pointer::PointerEventState as _;
use wm_input_base::input::pointer::PointerEventStateApi as _;
use wm_input_base::input::pointer::coalesce::CoalesceState as _;

use crate::seat::Seat;
use std::io;
use stilra_sys_display::evdev;
use wayland_server::protocol::wl_pointer::{Axis, ButtonState};
use wm_core_api::trace::InputId;
use wm_input::key_state::Record;
use wm_input::{chord, noop::is_noop};
use wm_kms_plan::plan::Result;
use wm_trace_model::Event;

#[inline]
fn profile_input(device: &evdev::Device, event: &evdev::InputEvent, slot: usize, id: InputId) {
    stilra_trace::profile::instant!(
        "evdev-input",
        [
            device.event_timestamp_ns(event).unwrap_or(0),
            u64::from(event.kind),
            // EV_KEY includes keyboard input even on routed devices. Only the
            // mouse button range is dispatched as pointer events below.
            if event.kind == 1 && !(272..=279).contains(&event.code) {
                id.value()
            } else {
                u64::from(event.code)
            },
            slot as u64,
        ]
    );
}

impl<H: SeatHost> Seat<'_, H> {
    pub fn read_input(&mut self, slot: usize, state: &mut State) -> Result<()> {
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
                    self.remove_input(slot, state);

                    return Ok(());
                }
            };

            // A read that did not fill the buffer drained the queue: the level-triggered
            // poll wakes again for later events, so the read that would only fail is spared.
            let drained = count < batch.len();

            // Idle devices report SYN-only or zero-delta batches; they change nothing.
            if is_noop(&batch[..count], &mut d.incomplete_frame) && !d.keys.dropped() {
                if drained {
                    return Ok(());
                }

                continue;
            }

            // The batch is delivered; pointer motion applies in a later coalesced frame.
            stilra_sys::event::note_work();

            let device = self.inputs[slot]
                .as_ref()
                .expect("the read slot holds its device");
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
                let input = self.inputs[slot]
                    .as_ref()
                    .expect("the read slot holds its device");

                let dropped = input.keys.dropped();

                // PERF: batch contiguous non-keyboard pointer records on combo
                // keyboard+mouse devices into a single `route_records` call.
                if routed && !dropped && is_routed_pointer_event(event) {
                    if profiling {
                        let id = state.trace.next_input_id();
                        profile_input(&input.device, event, slot, id);
                    }
                    routed_start.get_or_insert(idx);
                    continue;
                }

                if let Some(start) = routed_start.take() {
                    self.route_records(slot, &batch[start..idx], state);
                }

                if self.input_event(slot, event, time, &mut rel, state)? {
                    return Ok(());
                }
            }

            if let Some(start) = routed_start.take() {
                self.route_records(slot, &batch[start..count], state);
            }

            rel.flush::<H>(time, state);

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
        time: u32,
        rel: &mut RelAccumulator,
        state: &mut State,
    ) -> Result<bool> {
        let id = state.trace.next_input_id();
        let profiling = stilra_trace::profile::enabled();
        let device = self.inputs[slot]
            .as_mut()
            .expect("the read slot holds its device");

        if profiling {
            profile_input(&device.device, event, slot, id);
        }

        match device.keys.record(event) {
            Record::Ignore => return Ok(false),
            Record::Dispatch => {}
            Record::Resync => {
                rel.flush::<H>(time, state);
                if let Some(enabled) = device.device.num_lock_led().ok().flatten() {
                    H::set_num_lock(state, enabled);
                }

                self.release_pressed(slot, state);

                if let Some(route) = self.inputs[slot]
                    .as_mut()
                    .and_then(|device| device.routed.as_mut())
                {
                    crate::seat::route::register::<H>(route, state);
                }
                return Ok(false);
            }
        }

        if device.routed.is_some() && is_routed_pointer_event(event) {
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
            (0, 0) => rel.flush::<H>(time, state),
            // EV_LED / LED_NUML reports the kernel's effective indicator.
            (0x11, 0) if device.typing_keyboard => H::set_num_lock(state, event.value != 0),
            (1, _) if device.keys.transition(event, &mut self.held) => {
                // Flush any accumulated pointer motion before key/button delivery.
                rel.flush::<H>(time, state);
                return self.key_press(slot, event, id, time, state);
            }
            (2, code @ (6 | 8)) => {
                rel.flush::<H>(time, state);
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
        id: InputId,
        time: u32,
        state: &mut State,
    ) -> Result<bool> {
        let code = event.code;
        let down = event.value == 1;
        let device = self.inputs[slot]
            .as_mut()
            .expect("the read slot holds its device");
        let i = usize::from(code);
        let source = stilra_trace::profile::enabled()
            .then(|| device.device.event_timestamp_ns(event))
            .flatten();

        if device.typing_keyboard && down && code < 256 {
            state
                .seat
                .devices
                .typing(wm_backend_kms::routed::event_time_us(event));
        }
        if (272..=279).contains(&code) {
            H::pointer_button_from_device(
                state,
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
            let enabled = !state.consent.share.shortcuts.num_lock_led.unwrap_or(false);
            let led = device.device.set_num_lock_led(enabled);
            led.ok().flatten().unwrap_or(enabled)
        });

        let held = |left: usize, right: usize| self.held[left] != 0 || self.held[right] != 0;

        let ctrl_alt = held(29, 97) && held(56, 100);

        let binding = if state.seat.binding_mod == wm_core_api::keymap::ALT {
            held(56, 100)
        } else {
            held(125, 126)
        };

        let shift = binding && held(42, 54);

        if chord::exit_chord(state.session.lock.locked(), down, code, ctrl_alt, shift) {
            state.trace.push(Event::Key(id, true));
            state.trace.push(Event::Action("exit"));
            state.session.exit = true;
            return Ok(true);
        }

        if self.vt_key(code, (down, ctrl_alt), id, state) {
            return Ok(false);
        }

        if down || state.seat.pressed[i] {
            H::key_from_device(state, (time, code.into(), down), id, source, num_lock);
        }

        Ok(false)
    }
}

mod vt;

#[inline]
pub fn is_routed_pointer_event(event: &evdev::InputEvent) -> bool {
    matches!(
        (event.kind, event.code),
        (0, 0) | (2 | 3, _) | (1, 272..=279)
    )
}

/// Accumulates `REL_X`/`REL_Y` events within an `EV_SYN` frame so diagonal
/// pointer packets dispatch as a single relative motion instead of two.
#[derive(Default)]
pub struct RelAccumulator {
    dx: f64,
    dy: f64,
    source: Option<u64>,
}

impl RelAccumulator {
    #[inline]
    pub fn add_x(&mut self, dx: f64, source: Option<u64>) {
        self.dx += dx;
        if source.is_some() {
            self.source = source;
        }
    }

    #[inline]
    pub fn add_y(&mut self, dy: f64, source: Option<u64>) {
        self.dy += dy;
        if source.is_some() {
            self.source = source;
        }
    }

    #[inline]
    pub fn take(&mut self) -> Option<((f64, f64), Option<u64>)> {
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
    pub fn flush<H: SeatHost>(&mut self, time: u32, state: &mut State) {
        if let Some((delta, source)) = self.take() {
            H::pointer_relative(state, time, delta, delta, source);
        }
    }
}
