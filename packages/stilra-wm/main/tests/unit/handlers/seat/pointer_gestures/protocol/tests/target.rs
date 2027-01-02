//! A client's gesture stays with the surface it began on.

use std::collections::BTreeMap;
use stilra_input::Event as Input;
use stilra_journey::testing::PassHarness;
use stilra_wlclient::noop_core;
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop, protocol::*};
use wayland_protocols::wp::pointer_gestures::zv1::client::{
    zwp_pointer_gesture_pinch_v1 as pinch, zwp_pointer_gestures_v1::ZwpPointerGesturesV1,
};
use wm_input_ops::pointer_gestures::GestureDeliveryState as _;

#[derive(Default)]
struct Probe {
    globals: BTreeMap<String, u32>,
    seen: Vec<&'static str>,
}

stilra_journey::testing::peer::record_globals!(Probe);
noop_core!(Probe: wl_seat::WlSeat, wl_pointer::WlPointer, wl_compositor::WlCompositor, wl_surface::WlSurface);
delegate_noop!(Probe: ignore ZwpPointerGesturesV1);

impl Dispatch<pinch::ZwpPointerGesturePinchV1, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &pinch::ZwpPointerGesturePinchV1,
        event: pinch::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.seen.push(match event {
            pinch::Event::Begin { .. } => "begin",
            pinch::Event::Update { .. } => "update",
            pinch::Event::End { cancelled: 0, .. } => "end",
            _ => "cancelled",
        });
    }
}

#[stilra_unit::test]
fn a_gesture_ends_where_it_began() {
    let (harness, first) = PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let second = stilra_journey::testing::peer::connect(&display, &state.consent.policy);
    let mut peers = [first, second]
        .map(|stream| Some(stilra_journey::testing::peer::Peer::<Probe>::new(stream)));
    let mut pump = |peers: &mut [Option<stilra_journey::testing::peer::Peer<Probe>>],
                    state: &mut wm_state::State| {
        for _ in 0..2 {
            stilra_journey::testing::peer::pump(peers, || {
                display.dispatch_clients(state).unwrap();
                display.flush_clients().unwrap();
            });
        }
    };
    pump(&mut peers, &mut state);
    let _objects = [0, 1].map(|index: usize| {
        let peer = peers[index].as_ref().unwrap();
        let queue = peer.queue.handle();
        let pointer = peer
            .bind_default::<wl_seat::WlSeat>()
            .get_pointer(&queue, ());
        let surface = peer
            .bind_default::<wl_compositor::WlCompositor>()
            .create_surface(&queue, ());
        let gesture = peer
            .bind_default::<ZwpPointerGesturesV1>()
            .get_pinch_gesture(&pointer, &queue, ());
        (pointer, surface, gesture)
    });
    pump(&mut peers, &mut state);
    let [one, two] = [0, 1].map(|index| state.surfaces[index].obj.clone());

    let update = Input::PinchUpdate {
        dx: 0.,
        dy: 0.,
        scale: 1.5,
        rotation: 0.,
    };
    state.pointer.hover.over = Some(one.clone());
    state.gesture_event(0, 1, 1, Input::PinchBegin { fingers: 2 });
    // A window opens under the resting pointer.
    state.pointer.hover.over = Some(two);
    state.gesture_event(0, 2, 2, update);
    state.gesture_event(0, 3, 3, Input::PinchEnd { cancelled: false });
    pump(&mut peers, &mut state);
    let seen = |peers: &mut [Option<stilra_journey::testing::peer::Peer<Probe>>]| {
        [0, 1].map(|index| std::mem::take(&mut peers[index].as_mut().unwrap().probe.seen))
    };
    assert_eq!(seen(&mut peers), [vec!["begin", "update", "end"], vec![]]);

    // Nothing reaches a client behind the lock screen.
    state.pointer.hover.over = Some(one);
    state.gesture_event(0, 4, 4, Input::PinchBegin { fingers: 2 });
    state.session.lock.set_locked(true);
    state.pointer.hover.over = None;
    state.gesture_event(0, 5, 5, update);
    state.gesture_event(0, 6, 6, Input::PinchEnd { cancelled: false });
    pump(&mut peers, &mut state);
    assert_eq!(seen(&mut peers), [vec!["begin"], vec![]]);
}
