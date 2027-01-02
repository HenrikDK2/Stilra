//! Glue to `wm_input::route`: the surface view, the seat context, the Xwayland
//! sink and key delivery to the focused client.

use crate::{
    handlers::selection::dnd_grab::DndGrabState as _,
    state::{State, Surface},
    xwayland::FocusDelivery,
};

use wm_input::keyboard::KeyDispatch;
use wm_input::route::KeyEvent;
use wm_input::{InputContext, InputSink, keyboard::KeyLane};

/// Keys reach clients through the Xwayland focus handover first. A local wrapper:
/// the trait and `FocusDelivery` both live in other crates.
struct XFocus<'a>(&'a mut FocusDelivery);

impl InputSink for XFocus<'_> {
    fn hold_xkey(&mut self, serial: u32, event: KeyEvent, lane: KeyLane, mods: [u32; 4]) -> bool {
        let KeyEvent {
            time,
            key,
            down,
            before,
        } = event;
        self.0.hold(wm_xwayland::SeatKey {
            serial,
            time,
            key,
            down,
            before,
            mods,
            forwarded: lane == KeyLane::Forwarded,
        })
    }
}

/// The seat context borrowed from `State` fields.
macro_rules! seat_context {
    ($state:expr) => {
        wm_input::InputContext {
            seat: &mut $state.seat,
            serial: &mut $state.serial,
            focused: $state.focused.as_ref(),
            surfaces: &$state.surfaces,
            trace: &mut $state.trace,
        }
    };
}

pub(crate) use seat_context;

pub(crate) trait KeyDeliveryState {
    /// Abandon queued presses, but close already delivered keys whose up was
    /// waiting on the same focus ticket. The existing tracker rejects orphan ups.
    fn discard_xkeys(&mut self);

    fn change_xfocus(&mut self, next: Option<u32>);

    fn release_delivered_keys(&mut self);

    fn replay_xkey(&mut self, event: wm_xwayland::SeatKey);
}

impl KeyDeliveryState for State {
    fn discard_xkeys(&mut self) {
        let keys = std::mem::take(&mut self.x.focus.keys);
        let pending = !keys.is_empty() || self.x.focus.overflowed();
        for event in keys.into_iter().filter(|event| !event.down) {
            self.replay_xkey(event);
        }
        if pending {
            self.seat.send_modifiers(self.serial, self.focused.as_ref());
        }
    }

    fn change_xfocus(&mut self, next: Option<u32>) {
        self.discard_xkeys();
        self.x.focus.change(next);
    }

    fn release_delivered_keys(&mut self) {
        for key in 0..768 {
            if !self
                .seat
                .keyboards
                .iter()
                .any(|keyboard| keyboard.focused_presses.held(key))
            {
                continue;
            }
            for forwarded in [false, true] {
                self.serial = self.serial.wrapping_add(1);
                self.replay_xkey(wm_xwayland::SeatKey {
                    serial: self.serial,
                    time: 0,
                    key,
                    down: false,
                    before: self.seat.mods,
                    mods: self.seat.mods,
                    forwarded,
                });
            }
        }
    }

    fn replay_xkey(&mut self, event: wm_xwayland::SeatKey) {
        let lane = if event.forwarded {
            KeyLane::Forwarded
        } else {
            KeyLane::Seat
        };
        let delivered = wm_input::route::replay_key(
            seat_context!(self),
            KeyEvent::new((event.time, event.key, event.down), event.before),
            lane,
            (event.serial, event.mods),
        );
        self.record_key_grab(event.key, event.down && delivered, event.serial);
        if !event.down {
            self.dnd_key(event.key, false);
        }
    }
}

pub(super) trait KeyDeliveryStateParent {
    fn profile_dispatch_delay(
        &self,
        id: wm_core::trace::InputId,
        dispatch: &stilra_trace::profile::Span,
    );

    fn deliver_key(
        &mut self,
        event: KeyEvent,
        lane: KeyLane,
        id: wm_core::trace::InputId,
        dispatch: Option<&stilra_trace::profile::Span>,
    ) -> KeyDispatch;
}

impl KeyDeliveryStateParent for State {
    #[cold]
    fn profile_dispatch_delay(
        &self,
        id: wm_core::trace::InputId,
        dispatch: &stilra_trace::profile::Span,
    ) {
        if self.clock.fake_kms
            && stilra_sys::test_string!("WM_TEST_FRAME_PROFILE_DELAY").as_deref() == Some("input")
        {
            let _delay = stilra_trace::profile::span!(
                "input-dispatch-delay",
                [dispatch.timestamp_ns(), id.value(), 0, 0]
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    fn deliver_key(
        &mut self,
        event: KeyEvent,
        lane: KeyLane,
        id: wm_core::trace::InputId,
        dispatch: Option<&stilra_trace::profile::Span>,
    ) -> KeyDispatch {
        let ctx: InputContext<'_, _, Surface, _> = seat_context!(self);
        let mut sink = XFocus(&mut self.x.focus);
        let delivery = wm_input::route::deliver_key(ctx, &mut sink, event, lane, id, dispatch);
        let KeyEvent { key, down, .. } = event;
        self.record_key_grab(key, down && delivery.delivered, self.serial);
        if !down {
            self.dnd_key(key, false);
        }
        if delivery.held {
            KeyDispatch::FocusHeld
        } else if delivery.delivered {
            KeyDispatch::Focused
        } else {
            KeyDispatch::Other
        }
    }
}
