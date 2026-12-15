//! `zwp_pointer_gestures_v1` pinch gestures to [`PointerEvent::Pinch`].

use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::wp::pointer_gestures::zv1::client::{
    zwp_pointer_gesture_pinch_v1::{self as pinch, ZwpPointerGesturePinchV1},
    zwp_pointer_gestures_v1::{self as gestures, ZwpPointerGesturesV1},
};

use super::{PinchPhase, PointerEvent, Seat, SeatHandler};

/// The phase and cumulative scale of a pinch protocol event.
fn phase(event: &pinch::Event, last: f64) -> Option<(PinchPhase, f64)> {
    match event {
        pinch::Event::Begin { .. } => Some((PinchPhase::Begin, 1.0)),
        pinch::Event::Update { scale, .. } => Some((PinchPhase::Update, *scale)),
        pinch::Event::End { .. } => Some((PinchPhase::End, last)),
        _ => None,
    }
}

impl<D> Dispatch<ZwpPointerGesturesV1, (), D> for Seat<D::Key>
where
    D: SeatHandler + Dispatch<ZwpPointerGesturesV1, ()>,
{
    fn event(
        _: &mut D,
        _: &ZwpPointerGesturesV1,
        _: gestures::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
    }
}

impl<D> Dispatch<ZwpPointerGesturePinchV1, (), D> for Seat<D::Key>
where
    D: SeatHandler + Dispatch<ZwpPointerGesturePinchV1, ()>,
{
    fn event(
        app: &mut D,
        _: &ZwpPointerGesturePinchV1,
        event: pinch::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        let seat = app.seat();
        let Some((phase, scale)) = phase(&event, seat.pinch_scale) else {
            return;
        };
        seat.pinch_scale = scale;
        let (x, y) = seat.position;

        if let Some(key) = seat.pointer_focus {
            app.pointer_event(key, PointerEvent::Pinch { phase, scale, x, y });
        }
    }
}

#[test]
fn pinch_events_carry_a_cumulative_scale() {
    let update = pinch::Event::Update {
        time: 7,
        dx: 0.0,
        dy: 0.0,
        scale: 1.5,
        rotation: 0.0,
    };

    assert_eq!(phase(&update, 1.0), Some((PinchPhase::Update, 1.5)));
    assert_eq!(
        phase(
            &pinch::Event::End {
                serial: 1,
                time: 8,
                cancelled: 0
            },
            1.5
        ),
        Some((PinchPhase::End, 1.5))
    );
}
