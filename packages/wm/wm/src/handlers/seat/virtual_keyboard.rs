use crate::capture::policy::access;
use crate::handlers::*;
use std::sync::atomic::{AtomicBool, Ordering};
global_impl!(
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    |_s, _obj| {},
    visible = access::virtual_input
);
requests!(
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    (),
    |_s, _obj, req, _ud, init| {
        if let zwp_virtual_keyboard_manager_v1::Request::CreateVirtualKeyboard { id, .. } = req {
            init.init(id, AtomicBool::new(false));
        }
    }
);
impl Dispatch<zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1, AtomicBool> for State {
    fn destroyed(
        s: &mut Self,
        _: wayland_server::backend::ClientId,
        _: &zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
        active: &AtomicBool,
    ) {
        if active.load(Ordering::Relaxed) && !s.session_lock.locked() && !s.greeter {
            s.reset_input();
        }
    }

    fn request(
        s: &mut Self,
        _: &Client,
        keyboard: &zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
        req: zwp_virtual_keyboard_v1::Request,
        active: &AtomicBool,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use zwp_virtual_keyboard_v1::Request::*;

        if !access::can_inject(s, keyboard) {
            return;
        }
        active.store(true, Ordering::Relaxed);

        // The input method's own keys must not loop back into its keyboard grab.
        s.ime_keyboard_source(&keyboard.id());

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
            } => s.source_modifiers([mods_depressed, mods_latched, mods_locked, group]),
            _ => {}
        }

        s.ime_keyboard_source_done();
    }
}
