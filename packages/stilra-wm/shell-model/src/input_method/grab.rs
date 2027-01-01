//! The keyboard grab the input method holds.

use wayland_protocols_misc::zwp_input_method_v2::server::zwp_input_method_keyboard_grab_v2 as grab_object;
use wayland_server::Resource;
use wm_capture::policy::access::can_use_method;

#[derive(Default)]
pub struct Grab {
    pub object: Option<grab_object::ZwpInputMethodKeyboardGrabV2>,
    /// Keys whose press went to the grab: their release goes there too.
    pub pressed: [u64; 12],
    /// The key comes from the input method's own virtual keyboard.
    pub bypass: bool,
}

impl Grab {
    pub fn active(&self) -> Option<&grab_object::ZwpInputMethodKeyboardGrabV2> {
        self.object
            .as_ref()
            .filter(|grab| grab.is_alive() && !self.bypass && can_use_method(*grab))
    }
}
