use crate::Data;
use crate::prelude::*;
use wm_capture_ops::policy::access;
use wm_input_ops::virtual_input::VirtualInputState as _;
use wm_proto_base::handlers::seat::input_method::ImeGrab as _;
global_impl!(
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    |_s, _obj| {},
    visible = access::virtual_input
);
requests!(
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    Data<()>,
    |_s, _obj, req, _ud, init| {
        if let zwp_virtual_keyboard_manager_v1::Request::CreateVirtualKeyboard { id, .. } = req {
            init.init(id, Data(()));
        }
    }
);
requests!(
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
    Data<()>,
    |s, keyboard, req, _data, _init| {
        use zwp_virtual_keyboard_v1::Request::*;

        if !access::can_inject(s, keyboard) {
            s.refresh_virtual_input(wm_input_ops::ownership::Refresh::Policy);
            return;
        }

        // The input method's own keys must not loop back into its keyboard grab.
        s.ime_keyboard_source(&keyboard.id());

        match req {
            Keymap {
                format: 1,
                fd,
                size,
            } => s.virtual_keymap(keyboard, fd.into(), size),
            Key { time, key, state } => s.virtual_key(keyboard, time, key, state == 1),
            Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
            } => s.virtual_modifiers(keyboard, [mods_depressed, mods_latched, mods_locked, group]),
            _ => {}
        }

        s.ime_keyboard_source_done();
    }
);
