//! The input method protocol object and its popup surface; text inputs, the keyboard grab and the
//! relay between them live in `wm_proto_base::handlers::seat::input_method`.

use crate::handlers::*;
use crate::state::contracts::InputMethodPopupState as _;
use crate::user_data::Data;
pub(crate) mod method;
pub(crate) mod popup;

use wayland_protocols::wp::text_input::zv3::server::zwp_text_input_manager_v3 as ti_manager;
use wayland_protocols_misc::zwp_input_method_v2::server::{
    zwp_input_method_manager_v2 as method_manager, zwp_input_method_v2 as method_object,
    zwp_input_popup_surface_v2 as popup_object,
};
pub(crate) use wm_proto_base::handlers::seat::input_method::*;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, ti_manager::ZwpTextInputManagerV3, _>(
        1,
        wm_proto_base::user_data::Data(()),
    );
    display.create_global::<State, method_manager::ZwpInputMethodManagerV2, _>(1, Data(()));
}

#[cfg(feature = "unit-tests")]
mod tests {
    use wm_proto_base::handlers::seat::input_method::grab_live as live;

    #[stilra_unit::test]
    fn grab_is_dead_while_locked_or_without_text_input() {
        assert!(live(false, true));
        assert!(
            !live(true, true),
            "locked session must not feed the IME grab"
        );
        assert!(!live(false, false), "no enabled text input");
        assert!(!live(true, false));
    }
}
