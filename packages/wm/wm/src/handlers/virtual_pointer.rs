use super::*;
use wayland_protocols_wlr::virtual_pointer::v1::server::*;
restricted!(zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1);
requests!(
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    (),
    |_s, _o, req, _ud, init| {
        if let zwlr_virtual_pointer_manager_v1::Request::CreateVirtualPointer { id, .. } = req {
            init.init(id, ());
        }
    }
);
requests!(
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
    (),
    |s, _o, req, _ud, _init| {
        use zwlr_virtual_pointer_v1::Request::*;
        s.serial = s.serial.wrapping_add(1);

        match req {
            MotionAbsolute {
                time,
                x,
                y,
                x_extent,
                y_extent,
            } if x_extent > 0 && y_extent > 0 => s.motion(
                time,
                f64::from(x) * f64::from(s.w) / f64::from(x_extent),
                f64::from(y) * f64::from(s.h) / f64::from(y_extent),
            ),
            Motion { time, dx, dy } => {
                let (x, y) = s.host.position;
                s.motion(time, x + dx, y + dy)
            }
            Button {
                time,
                button,
                state: WEnum::Value(value),
            } => s.pointer_button(time, button, value),
            Axis {
                time,
                axis: WEnum::Value(axis),
                value,
            } => {
                for p in s.pointer_targets() {
                    p.axis(time, axis, value)
                }
            }
            Frame => {
                for p in s.pointer_targets() {
                    if p.version() >= 5 {
                        p.frame()
                    }
                }
            }
            _ => {}
        }
    }
);
pub fn register(d: &DisplayHandle) {
    d.create_global::<State, zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1, _>(
        1,
        (),
    );
}
