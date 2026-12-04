use super::*;
global!(zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1);
requests!(
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    (),
    |_s, _obj, req, _ud, init| {
        if let zwp_virtual_keyboard_manager_v1::Request::CreateVirtualKeyboard { id, .. } = req {
            init.init(id, ());
        }
    }
);
requests!(
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
    (),
    |s, _obj, req, _ud, _init| {
        use zwp_virtual_keyboard_v1::Request::*;
        match req {
            Keymap {
                format: 1,
                fd,
                size,
            } => s.set_keymap(fd.into(), size),
            Key { time, key, state } => s.key(time, key, state == 1),
            Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
            } => s.modifiers([mods_depressed, mods_latched, mods_locked, group]),
            Destroy => s.reset_input(),
            _ => {}
        }
    }
);
