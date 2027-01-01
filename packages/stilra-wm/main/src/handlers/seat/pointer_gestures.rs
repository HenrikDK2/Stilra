//! `zwp_pointer_gestures_v1`: swipe, pinch and hold from touchpads.

mod protocol;
pub use protocol::register;

use wayland_protocols::wp::pointer_gestures::zv1::server::{
    zwp_pointer_gesture_hold_v1 as hold, zwp_pointer_gesture_pinch_v1 as pinch,
    zwp_pointer_gesture_swipe_v1 as swipe, zwp_pointer_gestures_v1 as gestures,
};
