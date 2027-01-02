//! Protocol registration, per-client object caps, and destroy/disconnect cleanup
//! for `zwp_pointer_gestures_v1`.

use crate::handlers::*;
use crate::user_data::Data;
use wayland_protocols::wp::pointer_gestures::zv1::server::{
    zwp_pointer_gesture_hold_v1 as hold, zwp_pointer_gesture_pinch_v1 as pinch,
    zwp_pointer_gesture_swipe_v1 as swipe, zwp_pointer_gestures_v1 as gestures,
};

/// Most pointer gesture objects one client may hold at once (across swipe, pinch, hold).
pub const MAX_GESTURES_PER_CLIENT: usize = 64;

global!(gestures::ZwpPointerGesturesV1);
requests!(
    gestures::ZwpPointerGesturesV1,
    Data<()>,
    |state, manager, req, _ud, init| {
        let gestures = &mut state.seat.handlers.gestures;

        match req {
            gestures::Request::GetSwipeGesture { id, pointer } => {
                let obj = init.init(id, Data(()));
                gestures.prune_dead();
                if gestures.client_count(&obj.id()) >= MAX_GESTURES_PER_CLIENT {
                    manager.post_error(0u32, "too many pointer gestures");
                    return;
                }
                gestures.swipes.push((pointer, obj));
            }
            gestures::Request::GetPinchGesture { id, pointer } => {
                let obj = init.init(id, Data(()));
                gestures.prune_dead();
                if gestures.client_count(&obj.id()) >= MAX_GESTURES_PER_CLIENT {
                    manager.post_error(0u32, "too many pointer gestures");
                    return;
                }
                gestures.pinches.push((pointer, obj));
            }
            gestures::Request::GetHoldGesture { id, pointer } => {
                let obj = init.init(id, Data(()));
                gestures.prune_dead();
                if gestures.client_count(&obj.id()) >= MAX_GESTURES_PER_CLIENT {
                    manager.post_error(0u32, "too many pointer gestures");
                    return;
                }
                gestures.holds.push((pointer, obj));
            }
            _ => {}
        }
    }
);

impl Dispatch<swipe::ZwpPointerGestureSwipeV1, Data<()>> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        obj: &swipe::ZwpPointerGestureSwipeV1,
        req: swipe::Request,
        data: &Data<()>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        wm_dispatch_base::pending::note(state, obj, data, req.opcode());
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        obj: &swipe::ZwpPointerGestureSwipeV1,
        _: &Data<()>,
    ) {
        state
            .seat
            .handlers
            .gestures
            .swipes
            .retain(|(_, g)| g != obj);
    }
}

impl Dispatch<pinch::ZwpPointerGesturePinchV1, Data<()>> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        obj: &pinch::ZwpPointerGesturePinchV1,
        req: pinch::Request,
        data: &Data<()>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        wm_dispatch_base::pending::note(state, obj, data, req.opcode());
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        obj: &pinch::ZwpPointerGesturePinchV1,
        _: &Data<()>,
    ) {
        state
            .seat
            .handlers
            .gestures
            .pinches
            .retain(|(_, g)| g != obj);
    }
}

impl Dispatch<hold::ZwpPointerGestureHoldV1, Data<()>> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        obj: &hold::ZwpPointerGestureHoldV1,
        req: hold::Request,
        data: &Data<()>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        wm_dispatch_base::pending::note(state, obj, data, req.opcode());
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        obj: &hold::ZwpPointerGestureHoldV1,
        _: &Data<()>,
    ) {
        state.seat.handlers.gestures.holds.retain(|(_, g)| g != obj);
    }
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, gestures::ZwpPointerGesturesV1, _>(3, Data(()));
}
