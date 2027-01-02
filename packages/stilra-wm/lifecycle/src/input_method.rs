//! The input method protocol object and its popup surface; text inputs, the keyboard grab and the
//! relay between them live in `wm_proto_base::handlers::seat::input_method`.

use crate::prelude::*;
use wayland_protocols_misc::zwp_input_method_v2::server::{
    zwp_input_method_manager_v2 as method_manager, zwp_input_method_v2 as method_object,
    zwp_input_popup_surface_v2 as popup_object,
};
use wm_links::contracts::InputMethodPopupState as _;
use wm_proto_base::handlers::seat::input_method::*;

pub mod method;
pub mod popup;
