use crate::commit::cursor_surface::CursorSurfaceStateOps as _;
use crate::handlers::cleanup::notes::LifecycleNotes as _;
use crate::handlers::*;
use crate::input::keymap::KeymapStateApi as _;
use crate::user_data::Data;
global!(wl_seat::WlSeat, |_s, obj| {
    obj.capabilities(
        wl_seat::Capability::Keyboard | wl_seat::Capability::Pointer | wl_seat::Capability::Touch,
    );

    if obj.version() >= 2 {
        obj.name("seat0".into())
    }
});
requests!(wl_seat::WlSeat, Data<()>, |s, _obj, req, _ud, init| {
    match req {
        wl_seat::Request::GetKeyboard { id } => {
            let k = init.init(id, Data(()));
            s.init_keyboard(&k);
            s.seat
                .keyboards
                .push(crate::input::Keyboard::new(k, !s.seat.keys.pass.is_empty()));
        }
        wl_seat::Request::GetPointer { id } => {
            s.seat.pointers.push(init.init(id, Data(())));
        }
        wl_seat::Request::GetTouch { id } => {
            s.seat.touches.push(crate::input_devices::touch::Touch::new(
                init.init(id, Data(())),
            ));
        }
        _ => {}
    }
});
tracked_requests!(
    wl_keyboard::WlKeyboard,
    Data<()>,
    |_s, _obj, _req, _ud, _init| {}
);
tracked_requests!(
    wl_pointer::WlPointer,
    Data<()>,
    |s, obj, req, _ud, _init| {
        if let wl_pointer::Request::SetCursor {
            surface,
            hotspot_x,
            hotspot_y,
            ..
        } = req
        {
            s.pointer_set_cursor(obj, surface, (hotspot_x, hotspot_y));
        }
    }
);
tracked_requests!(wl_touch::WlTouch);
